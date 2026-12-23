use super::*;

#[test]
fn a_stamp_is_a_file_name() {
    let s = local_stamp();
    assert_eq!(s.len(), 15, "{s}");
    assert!(s.chars().all(|c| c.is_ascii_digit() || c == '-'));
}

#[test]
fn a_size_is_even() {
    assert_eq!(even(1281.0, 799.6), (1280, 798));
}

/// A real cast, start to end, of a white screen on a private X display (never
/// the person's): to a file, to an RTMP server that drops it once, and to one
/// that is not there. Run by hand:
///   Xtigervnc :97 …; DISPLAY=:97 HOME=<scratch> COVE_CAST_WINDOW=<id> cargo test -- a_cast_end_to_end --ignored
#[test]
#[ignore]
fn a_cast_end_to_end() {
    let window = u64::from_str_radix(std::env::var("COVE_CAST_WINDOW").expect("a window on a private display").trim_start_matches("0x"), 16).unwrap();
    let ff = encode::ffmpeg().unwrap();
    let home = PathBuf::from(std::env::var("HOME").unwrap());
    let serve = |n: u32| {
        Command::new(&ff)
            .args(["-hide_banner", "-loglevel", "warning", "-listen", "1", "-i", "rtmp://127.0.0.1:19361/app/THEKEY", "-c", "copy", "-y"])
            .arg(home.join(format!("server{n}.flv")))
            .stdin(Stdio::null())
            .stderr(std::fs::File::create(home.join(format!("server{n}.log"))).unwrap())
            .spawn()
            .unwrap()
    };
    let mut first = serve(1);
    let to = |name: &str, port: u32| Target { name: name.into(), url: format!("rtmp://127.0.0.1:{port}/app"), key: "THEKEY".into() };
    let plan = Plan { window, canvas: (1280, 720), fps: 30, rate: Rate::Constant(3000), sound: Sound { mic: false, computer: std::env::var_os("COVE_RECORD_SINK").is_some() }, file: true, to: vec![to("Up", 19361), to("Gone", 19362)] };
    let c = Cast::start(plan).unwrap();
    let nap = |s: u64| std::thread::sleep(Duration::from_secs(s));
    let state = |c: &Cast, n: &str| c.sinks().into_iter().find(|(k, _)| k == n).unwrap().1;
    nap(12);
    assert_eq!((state(&c, "Up"), state(&c, "Recording")), (State::On, State::On), "{:?}", c.check());
    assert!(matches!(state(&c, "Gone"), State::Retrying(_)), "{:?}", state(&c, "Gone"));
    let args = String::from_utf8_lossy(&Command::new("ps").args(["-eo", "args"]).output().unwrap().stdout).into_owned();
    assert!(!args.lines().any(|l| l.contains("mpegts") && l.contains("THEKEY")), "the key is in a sender's arguments");
    c.hide(true, Duration::from_secs(1));
    nap(4);
    c.hide(false, Duration::ZERO);
    nap(3);
    c.refit();
    nap(4);
    // The server goes; the next one is found again.
    let _ = first.kill();
    let _ = first.wait();
    let mut second = serve(2);
    nap(14);
    assert_eq!(state(&c, "Up"), State::On, "back on its own");
    assert!(matches!(state(&c, "Gone"), State::Failed(_)), "{:?}", state(&c, "Gone"));
    let (path, shared) = (c.path.clone().unwrap(), c.shared.clone());
    assert!(std::fs::metadata(&path).unwrap().len() > 10_000, "the file is written as it goes, not at the end");
    c.stop();
    for _ in 0..100 {
        if shared.sinks.lock().unwrap().iter().all(|(_, s)| matches!(*s.lock().unwrap(), State::Ended | State::Failed(_))) {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    fan::wait(&mut second, Duration::from_secs(8));
    println!("FILE {}", path.display());
}
