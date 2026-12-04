//! Seats: at most `seats` people use Cove at once; the rest wait in line on a
//! page that lets them in when a seat frees (operator, 2026-12-04: "limit
//! access to 5 active users at a time one for each replica, when going to
//! cove they can sit there and wait to get in until someone drops").
//!
//! A seat is held while its person keeps making requests. An open Cove asks
//! about once a second (cove.ndexr.io's nginx log, 2026-12-03/04: 297,645 gaps
//! between one session's requests, 99.9% under 7 s, 55 between 2 and 5
//! minutes), so a seat frees after `IDLE` with none: the tab closed, the laptop
//! asleep. A place in line is kept while the waiting page polls (`WAIT_STALE`).
//! The line is first come, first served: a newcomer never takes a seat that
//! someone already waiting is owed.
//!
//! Seat `i` is also console replica `i` (127.0.0.1:9000+i): multiuser.rs sets
//! the `ndx_seat` cookie, and nginx's `ndexr_app` upstream hashes on a key per
//! seat (crate handle_deploy.rs `SEAT_KEYS`), so each person seated has a
//! replica of their own. Admins take no seat and never wait (multiuser.rs).
//! `seats = 0` (the default) is no limit: an organisation running its own Cove
//! gets none unless it asks.
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const IDLE: Duration = Duration::from_secs(180);
pub const WAIT_STALE: Duration = Duration::from_secs(30);
pub const COOKIE: &str = "ndx_seat";

#[derive(Debug, PartialEq)]
pub enum Admit {
    Seat(usize),
    /// Place in line, from 1, and how many seats there are.
    Wait { position: usize, seats: usize },
}

pub struct Seats {
    held: Vec<Option<(String, Instant)>>,
    /// Who waits, in order, and when their page last asked.
    line: Vec<(String, Instant)>,
}

impl Seats {
    pub fn new(n: usize) -> Self {
        Seats { held: vec![None; n], line: Vec::new() }
    }

    fn expire(&mut self, now: Instant) {
        for s in &mut self.held {
            if s.as_ref().is_some_and(|(_, t)| now.duration_since(*t) > IDLE) {
                *s = None;
            }
        }
        self.line.retain(|(_, t)| now.duration_since(*t) <= WAIT_STALE);
    }

    /// `user` asks to be in: their seat (kept fresh), a free one when they
    /// are at the front of the line, or their place in it.
    pub fn admit(&mut self, user: &str, now: Instant) -> Admit {
        self.expire(now);
        if let Some(i) = self.held.iter().position(|s| s.as_ref().is_some_and(|(u, _)| u == user)) {
            self.held[i] = Some((user.to_owned(), now));
            return Admit::Seat(i);
        }
        let at = match self.line.iter().position(|(u, _)| u == user) {
            Some(i) => {
                self.line[i].1 = now;
                i
            }
            None => {
                self.line.push((user.to_owned(), now));
                self.line.len() - 1
            }
        };
        let free: Vec<usize> = (0..self.held.len()).filter(|i| self.held[*i].is_none()).collect();
        if at < free.len() {
            let i = free[0];
            self.held[i] = Some((user.to_owned(), now));
            self.line.remove(at);
            return Admit::Seat(i);
        }
        Admit::Wait { position: at + 1 - free.len(), seats: self.held.len() }
    }

    /// Signing out gives the seat back at once.
    pub fn release(&mut self, user: &str) {
        for s in &mut self.held {
            if s.as_ref().is_some_and(|(u, _)| u == user) {
                *s = None;
            }
        }
        self.line.retain(|(u, _)| u != user);
    }

    /// Who sits where, and the line, for /admin.
    pub fn view(&mut self, now: Instant) -> (Vec<Option<(String, u64)>>, Vec<String>) {
        self.expire(now);
        (
            self.held.iter().map(|s| s.as_ref().map(|(u, t)| (u.clone(), now.duration_since(*t).as_secs()))).collect(),
            self.line.iter().map(|(u, _)| u.clone()).collect(),
        )
    }
}

static LIVE: OnceLock<Mutex<Seats>> = OnceLock::new();

/// The server's seats; `n` is read once, from the config at the first ask.
pub fn live(n: usize) -> &'static Mutex<Seats> {
    LIVE.get_or_init(|| Mutex::new(Seats::new(n)))
}

/// The waiting page: says where they are and lets them in by itself.
pub fn waiting_body(position: usize, seats: usize) -> String {
    format!(
        "<main><h1>Cove is full</h1>\
         <p>{seats} people are using Cove. You are <b id=pos>number {position}</b> in line.</p>\
         <p>Keep this page open: it lets you in by itself when a seat frees. A seat frees 3 minutes after someone closes Cove.</p>\
         <script>\
         setInterval(async()=>{{try{{const r=await fetch('/__seat',{{credentials:'same-origin'}});const j=await r.json();\
         if(j.seated){{location.reload();}}else{{document.getElementById('pos').textContent='number '+j.position;}}}}catch(e){{}}}},5000);\
         </script></main>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_seats_then_a_line_in_order() {
        let mut s = Seats::new(5);
        let t = Instant::now();
        for (i, u) in ["a", "b", "c", "d", "e"].iter().enumerate() {
            assert_eq!(s.admit(u, t), Admit::Seat(i));
        }
        assert_eq!(s.admit("f", t), Admit::Wait { position: 1, seats: 5 });
        assert_eq!(s.admit("g", t), Admit::Wait { position: 2, seats: 5 });
        // A seated person keeps their seat, the same one.
        assert_eq!(s.admit("c", t), Admit::Seat(2));
        // c signs out: the first in line gets c's seat, not the second.
        s.release("c");
        // g is next after f, who is owed the free seat.
        assert_eq!(s.admit("g", t), Admit::Wait { position: 1, seats: 5 });
        assert_eq!(s.admit("f", t), Admit::Seat(2));
        assert_eq!(s.admit("g", t), Admit::Wait { position: 1, seats: 5 });
    }

    #[test]
    fn idle_seats_free_and_stale_waiters_drop() {
        let mut s = Seats::new(1);
        let t = Instant::now();
        assert_eq!(s.admit("a", t), Admit::Seat(0));
        assert_eq!(s.admit("b", t), Admit::Wait { position: 1, seats: 1 });
        // b's page keeps asking; a stops.
        let later = t + IDLE + Duration::from_secs(1);
        assert_eq!(s.admit("b", t + WAIT_STALE), Admit::Wait { position: 1, seats: 1 });
        assert_eq!(s.admit("b", later), Admit::Seat(0));
        // a comes back to a full Cove and waits.
        assert_eq!(s.admit("a", later), Admit::Wait { position: 1, seats: 1 });
        // A waiter whose page closed leaves the line.
        let mut s = Seats::new(1);
        s.admit("a", t);
        s.admit("b", t);
        s.admit("c", t + WAIT_STALE);
        assert_eq!(s.admit("c", t + WAIT_STALE + Duration::from_secs(5)), Admit::Wait { position: 1, seats: 1 });
    }

    #[test]
    fn a_newcomer_never_takes_a_seat_owed_to_the_line() {
        let mut s = Seats::new(2);
        let t = Instant::now();
        s.admit("a", t);
        s.admit("b", t);
        assert_eq!(s.admit("w", t), Admit::Wait { position: 1, seats: 2 });
        s.release("a");
        assert_eq!(s.admit("new", t), Admit::Wait { position: 1, seats: 2 });
        assert_eq!(s.admit("w", t), Admit::Seat(0));
        assert_eq!(s.admit("new", t), Admit::Wait { position: 1, seats: 2 });
    }
}
