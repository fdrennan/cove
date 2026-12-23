//! A picture of a project's running app, as a visitor's browser draws it: what
//! App shows in a headset's 3D space (ui/space.rs), where a web page cannot be
//! drawn into the scene. Taken with the agents' `look` (localagent/opencode).

use std::process::{Command, Stdio};
use std::sync::Mutex;

/// One at a time: each is a whole browser.
static ONE: Mutex<()> = Mutex::new(());

/// Where the app answers, from this computer.
fn address(host: &str, port: &str) -> String {
    if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) {
        format!("http://127.0.0.1:{port}/")
    } else {
        format!("https://{host}/")
    }
}

/// What `look` said of a page it did not picture, in one line.
fn why(said: &str) -> String {
    said.lines().map(str::trim).find(|l| !l.is_empty()).map_or_else(|| "the page could not be pictured".to_owned(), |l| l.trim_start_matches("look: ").to_owned())
}

/// The page as a PNG, base64. A page with errors on it is pictured all the
/// same: that is what the person needs to see.
pub fn take(host: &str, port: &str) -> Result<String, String> {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("cove-picture-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| format!("no room for a picture: {e}"))?;
    let png = dir.join("page.png");
    let run = || {
        let look = crate::host::localagent::opencode::write_look(&dir.join("look")).ok_or("there is no headless browser on this computer")?;
        let out = Command::new(look).arg(address(host, port)).arg(&png).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
        if out.status.code() == Some(2) {
            return Err(why(&String::from_utf8_lossy(&out.stdout)));
        }
        std::fs::read(&png).map(|b| crate::api::b64_encode(&b)).map_err(|_| why(&String::from_utf8_lossy(&out.stdout)))
    };
    let r = run();
    let _ = std::fs::remove_dir_all(&dir);
    r
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_app_on_a_port_is_pictured_there_and_any_other_at_its_address() {
        assert_eq!(super::address("a.ndexr.io", "11065"), "http://127.0.0.1:11065/");
        assert_eq!(super::address("a.ndexr.io", ""), "https://a.ndexr.io/");
        assert_eq!(super::address("a.ndexr.io", "80/@evil"), "https://a.ndexr.io/");
    }

    #[test]
    fn a_page_behind_a_sign_in_says_so() {
        assert_eq!(super::why("look: https://a/ sent the browser to https://b/ (it needs a sign-in), so its page was not looked at\n"), "https://a/ sent the browser to https://b/ (it needs a sign-in), so its page was not looked at");
        assert!(super::why("").contains("could not"));
    }
}
