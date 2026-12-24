//! A project's app in a window of its own, drawn by this computer's graphics
//! card, and that window found again so Record can take it.
//!
//! The App panel's page is drawn by the stack's WebKitGTK through the stack's
//! Mesa. On the Prefix's loader neither can reach NVIDIA's own driver, and
//! Intel's and AMD's only once the stack's Mesa carries them (gl.rs), so a 3D
//! page there is drawn by the processor. Measured 2026-12-23 with Xenogenesis
//! at 1600x900 on this project's own machine: 109 frames a second in the
//! system's Chrome on an RTX 3080 Ti, not one in 15 s through Mesa's software
//! renderer.
//!
//! So: the stack's own window for a web app (`app-window`, module Electron,
//! 2026-12-24), where the stack has it and its drivers reach this computer's
//! card. NVIDIA's do once `ndexr stack inject nvidia` has linked them, Intel's
//! and AMD's with the stack's Mesa. Nothing then has to be installed beside
//! Cove. Else the Chrome, Chromium, Edge or Brave the person already has, in
//! app mode (no tabs, no address bar). app-window takes the same switches.
//! Either runs under a profile of Cove's own. The profile keeps
//! a sign-in between starts, and makes the window's class and its X11 backend
//! ours to choose whether or not their browser is already open: FFmpeg's
//! x11grab can take an X11 window and no other.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// The window's class, by which `window` finds it.
const CLASS: &str = "cove-app";

const BROWSERS: [&str; 8] =
    ["/usr/bin/google-chrome", "/usr/bin/google-chrome-stable", "/opt/google/chrome/chrome", "/usr/bin/chromium", "/usr/bin/chromium-browser", "/usr/bin/microsoft-edge", "/usr/bin/brave-browser", "/snap/bin/chromium"];

/// What the browser keeps of Cove's environment. All else is dropped: Cove's
/// desk runs with the stack's libraries and drivers named in it (desk.rs), and
/// a browser started with those loads them in place of its own, which leaves it
/// blank or drawing in software again.
const KEEP: [&str; 14] = [
    "HOME", "USER", "LOGNAME", "DISPLAY", "XAUTHORITY", "XDG_RUNTIME_DIR", "XDG_SESSION_TYPE", "XDG_CURRENT_DESKTOP", "DBUS_SESSION_BUS_ADDRESS", "PULSE_SERVER", "LANG", "LC_ALL", "TZ", "XMODIFIERS",
];

fn browser() -> Option<&'static Path> {
    BROWSERS.iter().map(Path::new).find(|p| p.is_file())
}

/// Whether the stack's window would draw on the graphics card. Asked at every
/// frame, so answered once: a stack or driver that arrives later is seen at
/// Cove's next start.
fn stack_window() -> bool {
    static IS: OnceLock<bool> = OnceLock::new();
    *IS.get_or_init(|| stack_draws(Path::new("/opt/ndexr/stack"), Path::new("/opt/ndexr/host_injections"), Path::new("/proc/driver/nvidia/version").is_file(), &super::gl::kernel_drivers()))
}

fn stack_draws(stack: &Path, injected: &Path, nvidia: bool, kernel: &[String]) -> bool {
    let sw = stack.join(format!("{}-{}-linux-gnu/eb/software", std::env::consts::ARCH, if cfg!(target_arch = "x86_64") { "pc" } else { "unknown" }));
    let versions = |name: &str| std::fs::read_dir(sw.join(name)).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    versions("Electron").iter().any(|v| v.join("bin/app-window").is_file())
        && ((nvidia && injected.join("nvidia/lib/libEGL_nvidia.so.0").exists())
            || versions("Mesa").iter().any(|v| super::gl::hardware(kernel, |m| v.join(format!("lib/dri/{m}_dri.so")).is_file())))
}

/// Whether this computer can open one.
pub(crate) fn supported() -> bool {
    std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty()) && (stack_window() || browser().is_some())
}

/// $XDG_DATA_HOME/cove/app-window, else ~/.local/share/cove/app-window.
fn profile() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/share")))?;
    Some(base.join("cove/app-window"))
}

fn args(url: &str, profile: &Path) -> Vec<String> {
    vec![
        format!("--app={url}"),
        format!("--user-data-dir={}", profile.display()),
        format!("--class={CLASS}"),
        "--ozone-platform=x11".into(),
        "--window-size=1600,900".into(),
        "--no-first-run".into(),
        "--no-default-browser-check".into(),
        // Covered by Cove it is still being recorded: Chrome stops drawing a
        // window nobody can see (2026-12-23, a still picture for 10 s).
        "--disable-backgrounding-occluded-windows".into(),
        "--disable-renderer-backgrounding".into(),
        // A site plays its sound at once, as it does in the App panel.
        "--autoplay-policy=no-user-gesture-required".into(),
    ]
}

/// Open `url` in its own window.
pub(crate) fn open(url: &str) -> Result<(), String> {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return Err(format!("{url}: not a web address"));
    }
    let mut cmd = if stack_window() {
        let mut c = Command::new("/bin/bash");
        c.args(["--noprofile", "--norc", "-c", "set +u; . /opt/ndexr/stack/use.sh >/dev/null 2>&1 && ml Electron >/dev/null 2>&1 && exec app-window \"$@\"", "app-window"]);
        c
    } else {
        Command::new(browser().ok_or("No Chrome, Chromium, Edge or Brave on this computer.")?)
    };
    let profile = profile().ok_or("HOME is not set.")?;
    std::fs::create_dir_all(&profile).map_err(|e| format!("{}: {e}", profile.display()))?;
    let mut child = cmd
        .args(args(url, &profile))
        .env_clear()
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .envs(KEEP.iter().filter_map(|k| Some((*k, std::env::var_os(k)?))))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{}: {e}", cmd.get_program().to_string_lossy()))?;
    // Reaped when it ends; it outlives Cove if the person leaves it open.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// A window's X11 id and its size in pixels.
pub(crate) type Window = (u64, (u32, u32));

/// The newest such window on the screen. Looked for once a second: it asks the
/// X server about every window there is, and Cove asks at every frame.
pub(crate) fn window() -> Option<Window> {
    thread_local! { static LAST: Cell<Option<(Instant, Option<Window>)>> = const { Cell::new(None) }; }
    if let Some((_, w)) = LAST.get().filter(|(t, _)| t.elapsed() < Duration::from_secs(1)) {
        return w;
    }
    let w = super::xwin::by_class(CLASS);
    LAST.set(Some((Instant::now(), w)));
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_addresses_open() {
        assert!(open("file:///etc/passwd").is_err());
        assert!(open("--load-extension=/tmp/x").is_err());
    }

    #[test]
    fn the_browser_gets_nothing_of_the_stack() {
        for k in ["LD_LIBRARY_PATH", "LIBGL_ALWAYS_SOFTWARE", "GBM_ALWAYS_SOFTWARE", "__EGL_VENDOR_LIBRARY_DIRS", "XDG_DATA_DIRS", "GIO_MODULE_DIR"] {
            assert!(!KEEP.contains(&k), "{k}");
        }
        let a = args("http://127.0.0.1:11065/", Path::new("/p"));
        assert_eq!(a[0], "--app=http://127.0.0.1:11065/");
        assert!(a.contains(&"--ozone-platform=x11".to_owned()));
    }

    #[test]
    fn the_stack_window_needs_a_driver_it_can_reach() {
        let d = std::env::temp_dir().join(format!("cove-play-{}", std::process::id()));
        let (stack, inj) = (d.join("stack"), d.join("inj"));
        let put = |p: PathBuf| { std::fs::create_dir_all(p.parent().unwrap()).unwrap(); std::fs::write(p, "").unwrap(); };
        let sw = stack.join(format!("{}-{}-linux-gnu/eb/software", std::env::consts::ARCH, if cfg!(target_arch = "x86_64") { "pc" } else { "unknown" }));
        let intel = ["i915".to_owned()];
        assert!(!stack_draws(&stack, &inj, true, &intel), "no stack");
        put(sw.join("Electron/1/bin/app-window"));
        assert!(!stack_draws(&stack, &inj, true, &intel), "no driver linked");
        put(inj.join("nvidia/lib/libEGL_nvidia.so.0"));
        assert!(stack_draws(&stack, &inj, true, &[]));
        assert!(!stack_draws(&stack, &inj, false, &intel), "links left from a card that is gone");
        put(sw.join("Mesa/1/lib/dri/iris_dri.so"));
        assert!(stack_draws(&stack, &inj, false, &intel));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Opens a real window: DISPLAY and COVE_PLAY_URL name where and what.
    #[test]
    #[ignore = "needs a display and a site"]
    fn a_window_opens_and_is_recorded() {
        use crate::host::broadcast::{even, Cast, Plan, Rate, Sound};
        crate::desktop::xwin::set_window(1);
        open(&std::env::var("COVE_PLAY_URL").unwrap()).unwrap();
        let nap = |s| std::thread::sleep(std::time::Duration::from_secs(s));
        let (w, size) = (0..30).find_map(|_| { nap(1); window() }).expect("the window");
        println!("window {w:#x} {size:?}");
        nap(8);
        let c = Cast::start(Plan { window: w, canvas: even(size.0 as f32, size.1 as f32), fps: 60, rate: Rate::Quality, sound: Sound { mic: false, computer: false }, file: true, to: vec![] }).unwrap();
        nap(20);
        c.check().unwrap();
        // What was held goes out and the file is closed on the cast's thread.
        let path = c.stop().unwrap();
        nap(12);
        let len = std::fs::metadata(&path).unwrap().len();
        println!("saved {} ({len} bytes)", path.display());
        assert!(len > 100_000, "a moving picture");
    }
}
