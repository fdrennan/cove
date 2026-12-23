//! One encode, many outputs. The encoder writes an MPEG transport stream; it
//! is cut into pieces here, held back a few seconds, and handed to each sink:
//! the video file, YouTube, Twitch. A sink is an FFmpeg of its own that only
//! copies, so one that fails, stalls or reconnects never touches the others
//! or the encoder, and it can join at any keyframe.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const PACKET: usize = 188;
/// FFmpeg's mpegts muxer gives the first stream mapped, the picture, this
/// PID, and the stream table this one.
const VIDEO: u16 = 0x100;
const PMT: u16 = 0x1000;

/// A run of whole TS packets, never more than one picture. `start`: a picture
/// begins with it, and everything before it is complete (the muxer writes one
/// packet of picture or sound out before the next). A `key` piece starts at a
/// keyframe and carries the stream tables in front of it, so a sink can start
/// on it.
#[derive(Clone, Debug)]
pub struct Piece {
    pub start: bool,
    pub key: bool,
    pub data: Arc<Vec<u8>>,
}

#[derive(Default)]
pub struct Splitter {
    rest: Vec<u8>,
    pat: Vec<u8>,
    pmt: Vec<u8>,
}

impl Splitter {
    /// A new encoder starts a new stream: half a packet of the old one is not
    /// its beginning.
    pub fn restart(&mut self) {
        self.rest.clear();
    }

    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Piece> {
        self.rest.extend_from_slice(bytes);
        let whole = self.rest.len() / PACKET * PACKET;
        let run: Vec<u8> = self.rest.drain(..whole).collect();
        let mut out = Vec::new();
        let (mut start, mut key, mut data) = (false, false, Vec::new());
        for p in run.chunks_exact(PACKET) {
            let pid = (u16::from(p[1] & 0x1f) << 8) | u16::from(p[2]);
            match pid {
                0 => self.pat = p.to_vec(),
                PMT => self.pmt = p.to_vec(),
                _ => {}
            }
            // The first packet of a picture. Its adaptation field says "random
            // access" when it is a keyframe.
            if pid == VIDEO && p[1] & 0x40 != 0 {
                if !data.is_empty() {
                    out.push(Piece { start, key, data: Arc::new(std::mem::take(&mut data)) });
                }
                (start, key) = (true, p[3] & 0x20 != 0 && p[4] > 0 && p[5] & 0x40 != 0);
                if key {
                    data.extend_from_slice(&self.pat);
                    data.extend_from_slice(&self.pmt);
                }
            }
            data.extend_from_slice(p);
        }
        if !data.is_empty() {
            out.push(Piece { start, key, data: Arc::new(data) });
        }
        out
    }
}

/// What is held before it leaves: long enough that hiding the screen takes
/// back what had just been on it.
pub struct Held {
    delay: Duration,
    queue: VecDeque<(Instant, Piece)>,
    /// After a cut: nothing in before this, and then from a keyframe on.
    reopen: Option<Instant>,
}

impl Held {
    pub fn new(delay: Duration) -> Held {
        Held { delay, queue: VecDeque::new(), reopen: None }
    }

    pub fn push(&mut self, p: Piece, now: Instant) {
        if let Some(t) = self.reopen {
            if now < t || !p.key {
                return;
            }
            self.reopen = None;
        }
        self.queue.push_back((now, p));
    }

    /// What has waited its time, up to the last whole picture: what is behind
    /// it may be cut, and half a picture would show as a broken one.
    pub fn due(&mut self, now: Instant) -> Vec<Piece> {
        let n = self.queue.iter().take_while(|(at, _)| now.saturating_duration_since(*at) >= self.delay).count();
        let n = (0..=n).rev().find(|i| self.queue.get(*i).is_some_and(|(_, p)| p.start)).unwrap_or(0);
        self.queue.drain(..n).map(|(_, p)| p).collect()
    }

    /// Throw away the last `back` of what is held, and take nothing more for
    /// `settle`: the encoder still has frames from before the hide in it.
    pub fn cut(&mut self, now: Instant, back: Duration, settle: Duration) {
        self.queue.retain(|(at, _)| now.saturating_duration_since(*at) > back);
        // The picture it ends in may have lost its end.
        while self.queue.pop_back().is_some_and(|(_, p)| !p.start) {}
        self.reopen = Some(now + settle);
    }

    pub fn rest(&mut self) -> Vec<Piece> {
        self.queue.drain(..).map(|(_, p)| p).collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Connecting,
    On,
    /// It was cut off, or has not got through yet; tried again on its own.
    Retrying(String),
    /// Given up, with why.
    Failed(String),
    Ended,
}

/// How a sink's FFmpeg is started, each time it is.
pub struct Make {
    pub name: String,
    /// The command, and a file to delete once it has been read (a stream key).
    pub command: Box<dyn Fn() -> Result<(Command, Option<std::path::PathBuf>), String> + Send>,
    /// A stream is started again when it drops; a file is not.
    pub again: bool,
    /// Never shown: a stream key.
    pub secret: String,
}

pub struct Sink {
    pub name: String,
    pub state: Arc<Mutex<State>>,
    tx: SyncSender<Piece>,
    /// Fell behind (its uplink is slower than the stream): it takes nothing
    /// until the next keyframe rather than a picture with holes in it.
    waiting: bool,
    thread: std::thread::JoinHandle<()>,
}

/// Pieces a sink may be behind by: about 15 s of stream.
const BEHIND: usize = 450;
/// Tries before a stream that never got through is given up on.
const TRIES: u32 = 4;

impl Sink {
    pub fn start(make: Make) -> Sink {
        let (tx, rx) = sync_channel(BEHIND);
        let state = Arc::new(Mutex::new(State::Connecting));
        let (name, s) = (make.name.clone(), state.clone());
        let thread = std::thread::spawn(move || run(make, rx, &s));
        Sink { name, state, tx, waiting: true, thread }
    }

    pub fn push(&mut self, p: &Piece) {
        if self.waiting && !p.key {
            return;
        }
        self.waiting = matches!(self.tx.try_send(p.clone()), Err(TrySendError::Full(_)));
    }

    /// No more: it finishes what it has, and the file is closed properly.
    pub fn finish(self) {
        drop(self.tx);
        let _ = self.thread.join();
    }
}

fn set(state: &Mutex<State>, s: State) {
    *state.lock().unwrap() = s;
}

/// Seconds before the nth try: 1, 2, 4 … at most 20.
fn backoff(n: u32) -> Duration {
    Duration::from_secs((1u64 << n.min(5)).min(20))
}

fn run(make: Make, rx: Receiver<Piece>, state: &Arc<Mutex<State>>) {
    let (mut tries, mut ever) = (0u32, false);
    loop {
        let (end, got_through) = once(&make, &rx, state);
        ever |= got_through;
        let why = match end {
            Ok(()) => {
                set(state, State::Ended);
                return;
            }
            Err(why) if make.secret.is_empty() => why,
            Err(why) => why.replace(&make.secret, "<stream key>"),
        };
        tries = if got_through { 0 } else { tries + 1 };
        if !make.again || (!ever && tries >= TRIES) {
            set(state, State::Failed(why));
            return;
        }
        set(state, State::Retrying(why));
        // Waited out while emptying the queue: what was sent meanwhile is
        // past, and the next try starts at a keyframe of its own.
        let until = Instant::now() + backoff(tries);
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            match rx.recv_timeout(left) {
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => {
                    set(state, State::Ended);
                    return;
                }
            }
        }
    }
}

/// One FFmpeg, from its start to its end: Ok when the broadcast ended, Err
/// with FFmpeg's words when it went first. True: it had got through.
fn once(make: &Make, rx: &Receiver<Piece>, state: &Arc<Mutex<State>>) -> (Result<(), String>, bool) {
    let (mut cmd, once_read) = match (make.command)() {
        Ok(c) => c,
        Err(e) => return (Err(e), false),
    };
    let forget = |f: &Option<std::path::PathBuf>| {
        if let Some(f) = f {
            let _ = std::fs::remove_file(f);
        }
    };
    let mut child = match cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
        Ok(c) => c,
        Err(e) => {
            forget(&once_read);
            return (Err(format!("FFmpeg: {e}")), false);
        }
    };
    let (mut stdin, out, err) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let through = Arc::new(Mutex::new(false));
    // FFmpeg's -progress: a size that grows for two seconds is a server that
    // took the stream; one that refuses the key closes before that.
    let watch = out.map(|out| {
        let (through, state, file) = (through.clone(), state.clone(), once_read.clone());
        std::thread::spawn(move || {
            let mut first: Option<Instant> = None;
            for l in BufReader::new(out).lines().map_while(Result::ok) {
                if l.strip_prefix("total_size=").and_then(|n| n.parse::<u64>().ok()).is_some_and(|n| n > 0) {
                    if let Some(f) = &file {
                        let _ = std::fs::remove_file(f);
                    }
                    if first.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(2) {
                        *through.lock().unwrap() = true;
                        set(&state, State::On);
                    }
                }
            }
        })
    });
    let said = err.map(|err| std::thread::spawn(move || BufReader::new(err).lines().map_while(Result::ok).filter(|l| !l.trim().is_empty()).last().unwrap_or_default()));
    let mut started = false;
    let ended = loop {
        match rx.recv() {
            Err(_) => break true,
            Ok(p) if !started && !p.key => {}
            Ok(p) => {
                started = true;
                if stdin.as_mut().is_none_or(|i| i.write_all(&p.data).is_err()) {
                    break false;
                }
            }
        }
    };
    drop(stdin);
    wait(&mut child, Duration::from_secs(20));
    forget(&once_read);
    let why = said.and_then(|t| t.join().ok()).unwrap_or_default();
    if let Some(w) = watch {
        let _ = w.join();
    }
    let got = *through.lock().unwrap();
    let end = if ended { Ok(()) } else { Err(if why.is_empty() { "the connection closed".to_owned() } else { why }) };
    (end, got)
}

/// Wait for `child`, killed when it outlasts `limit`.
pub fn wait(child: &mut Child, limit: Duration) {
    let until = Instant::now() + limit;
    while Instant::now() < until {
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(pid: u16, key: bool, mark: u8) -> Vec<u8> {
        let mut p = vec![mark; PACKET];
        p[0] = 0x47;
        p[1] = (pid >> 8) as u8 | if key { 0x40 } else { 0 };
        p[2] = pid as u8;
        p[3] = if key { 0x30 } else { 0x10 };
        if key {
            (p[4], p[5]) = (7, 0x50);
        }
        p
    }

    /// A piece that starts a picture.
    fn piece(key: bool, mark: u8) -> Piece {
        Piece { start: true, key, data: Arc::new(vec![mark]) }
    }

    #[test]
    fn a_keyframe_starts_a_piece_with_the_tables_in_front() {
        let mut s = Splitter::default();
        let all: Vec<u8> = [packet(0, false, 1), packet(PMT, false, 2), packet(VIDEO, true, 3), packet(VIDEO, false, 4), packet(VIDEO, true, 5)].concat();
        // Cut anywhere, a packet is only used whole.
        let mut got = s.feed(&all[..500]);
        got.extend(s.feed(&all[500..]));
        let keys: Vec<&Piece> = got.iter().filter(|p| p.key).collect();
        assert_eq!(keys.len(), 2);
        for k in keys {
            assert_eq!((k.data[0], k.data[4]), (0x47, 1), "the program table");
            assert_eq!(k.data[PACKET + 4], 2, "the stream table");
            assert_eq!(k.data[2 * PACKET + 1] & 0x40, 0x40, "then the keyframe");
        }
    }

    #[test]
    fn hiding_takes_back_what_was_held_and_returns_on_a_keyframe() {
        let t = Instant::now();
        let s = Duration::from_secs;
        let mut h = Held::new(s(4));
        h.push(piece(true, 1), t);
        h.push(piece(false, 2), t + s(1));
        h.push(Piece { start: false, ..piece(false, 3) }, t + s(1));
        h.push(piece(false, 4), t + s(3));
        assert!(h.due(t + s(3)).is_empty(), "nothing leaves early");
        // The last second goes, and the picture before it, which may have lost
        // its end; what is older stays and still leaves in time.
        h.cut(t + s(3), s(1), s(2));
        h.push(piece(true, 5), t + s(4));
        h.push(piece(false, 6), t + s(6));
        h.push(piece(true, 7), t + s(7));
        h.push(piece(false, 8), t + s(8));
        let out: Vec<u8> = h.due(t + s(60)).iter().map(|p| p.data[0]).collect();
        assert_eq!(out, [1, 7]);
    }

    #[test]
    fn half_a_picture_never_leaves() {
        let t = Instant::now();
        let later = t + Duration::from_secs(60);
        let half = |m| Piece { start: false, ..piece(false, m) };
        let mut h = Held::new(Duration::from_secs(4));
        h.push(piece(true, 1), t);
        h.push(half(2), t);
        assert!(h.due(later).is_empty(), "its end has not come");
        h.push(half(3), t);
        h.push(piece(false, 4), t);
        assert_eq!(h.due(later).iter().map(|p| p.data[0]).collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!(h.rest().len(), 1);
    }

    #[test]
    fn a_stream_never_accepted_is_given_up_on_and_its_key_is_never_said() {
        let make = Make {
            name: "x".into(),
            again: false,
            secret: "KEY123".into(),
            command: Box::new(|| {
                let mut c = Command::new("sh");
                c.args(["-c", "echo 'rtmps://x/app/KEY123: refused' >&2"]);
                Ok((c, None))
            }),
        };
        let mut s = Sink::start(make);
        for _ in 0..200 {
            s.push(&piece(true, 0));
            if !matches!(*s.state.lock().unwrap(), State::Connecting) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(*s.state.lock().unwrap(), State::Failed("rtmps://x/app/<stream key>: refused".into()));
    }
}
