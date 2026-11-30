//! Okta directly (no IAM Identity Center): Okta's device authorization grant
//! for an id token, which an IAM role that trusts Okta as a web identity
//! provider exchanges for keys (`sts assume-role-with-web-identity`, a call
//! that needs no AWS keys of its own).
//!
//! What the person's Okta and AWS admins set up once: an Okta OIDC native
//! app with the Device Authorization grant (its client id goes in Cove), and
//! an IAM OIDC identity provider for the Okta issuer with a role whose trust
//! policy allows that app's audience.
//!
//! Okta's refresh token is held in memory only, so a restarted Cove signs in
//! again (one click while the Okta browser session lasts).

use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::{aws, keys_of, set_keys, set_waiting, Keys, Private};
use crate::api::{AwsLogin, AwsSetup, DeviceCode};

static REFRESH: Mutex<Option<String>> = Mutex::new(None);

pub(crate) fn forget() {
    *REFRESH.lock().unwrap() = None;
}

/// The OAuth endpoints: the org server, or a custom one ("default", an id).
pub(crate) fn base(domain: &str, auth_server: &str) -> String {
    let d = domain.trim().trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/');
    match auth_server.trim() {
        "" | "org" => format!("https://{d}/oauth2/v1"),
        a => format!("https://{d}/oauth2/{a}/v1"),
    }
}

pub(crate) fn form(pairs: &[(&str, &str)]) -> String {
    let enc = |s: &str| {
        s.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
                b' ' => "+".into(),
                _ => format!("%{b:02X}"),
            })
            .collect::<String>()
    };
    pairs.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&")
}

/// POST a form to Okta and read its JSON, error answers included. The body
/// goes on stdin, so no code or token is on curl's command line.
fn post(url: &str, pairs: &[(&str, &str)]) -> Result<Value, String> {
    let mut child = Command::new("curl")
        .args(["-s", "-m", "20", "-X", "POST", "-H", "Accept: application/json", "-H", "Content-Type: application/x-www-form-urlencoded", "--data-binary", "@-", url])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("could not start curl: {e}"))?;
    {
        use std::io::Write;
        let mut i = child.stdin.take().unwrap();
        i.write_all(form(pairs).as_bytes()).map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    serde_json::from_slice(&out.stdout).map_err(|_| format!("Okta did not answer at {url}"))
}

fn okta_of(s: &AwsSetup) -> Result<(String, String, String), String> {
    match &s.login {
        AwsLogin::Okta { domain, client_id, auth_server, role_arn } => Ok((base(domain, auth_server), client_id.clone(), role_arn.clone())),
        _ => Err("this sign-in is not Okta".into()),
    }
}

fn okta_error(v: &Value) -> Option<String> {
    let e = v["error"].as_str()?;
    Some(format!("Okta: {}", v["error_description"].as_str().unwrap_or(e)))
}

/// Ask for a code, show it, and wait for the person to approve it in Okta.
pub(crate) fn device_flow(s: &AwsSetup) -> Result<(), String> {
    let (base, client, role) = okta_of(s)?;
    let d = post(&format!("{base}/device/authorize"), &[("client_id", &client), ("scope", "openid profile offline_access")])?;
    if let Some(e) = okta_error(&d) {
        return Err(e);
    }
    let device = d["device_code"].as_str().ok_or("Okta gave no device code")?.to_owned();
    let url = d["verification_uri_complete"].as_str().or(d["verification_uri"].as_str()).ok_or("Okta gave no sign-in page")?;
    set_waiting(DeviceCode { url: url.to_owned(), code: d["user_code"].as_str().unwrap_or("").to_owned() });
    let mut every = d["interval"].as_u64().unwrap_or(5).max(1);
    let until = Instant::now() + Duration::from_secs(d["expires_in"].as_u64().unwrap_or(600));
    loop {
        std::thread::sleep(Duration::from_secs(every));
        if Instant::now() > until {
            return Err("the Okta code expired before it was approved: sign in again".into());
        }
        let t = post(&format!("{base}/token"), &[("grant_type", "urn:ietf:params:oauth:grant-type:device_code"), ("device_code", &device), ("client_id", &client)])?;
        match t["error"].as_str() {
            Some("authorization_pending") => continue,
            Some("slow_down") => {
                every += 5;
                continue;
            }
            Some(_) => return Err(okta_error(&t).unwrap_or_default()),
            None => {}
        }
        let id = t["id_token"].as_str().ok_or("Okta gave no id token: the app needs the openid scope")?;
        *REFRESH.lock().unwrap() = t["refresh_token"].as_str().map(str::to_owned);
        let k = assume(s, &role, id)?;
        set_keys(k);
        *super::SIGNIN.lock().unwrap() = None;
        return Ok(());
    }
}

/// Fresh keys from the Okta session's refresh token, without the person.
pub(crate) fn renew(s: &AwsSetup) -> Result<Keys, String> {
    let (base, client, role) = okta_of(s)?;
    let refresh = REFRESH.lock().unwrap().clone().ok_or("Signed out of Okta: sign in again")?;
    let t = post(&format!("{base}/token"), &[("grant_type", "refresh_token"), ("refresh_token", &refresh), ("client_id", &client), ("scope", "openid profile offline_access")])?;
    if let Some(e) = okta_error(&t) {
        forget();
        return Err(format!("{e} - sign in again"));
    }
    if let Some(r) = t["refresh_token"].as_str() {
        *REFRESH.lock().unwrap() = Some(r.to_owned());
    }
    assume(s, &role, t["id_token"].as_str().ok_or("Okta gave no id token")?)
}

/// The id token for an hour of the role's keys. The token goes in a 0600
/// file (`--cli-input-json`), never on the command line.
fn assume(s: &AwsSetup, role: &str, id_token: &str) -> Result<Keys, String> {
    let who: String = std::env::var("USER").unwrap_or_default().chars().filter(|c| c.is_ascii_alphanumeric() || "=,.@-_".contains(*c)).take(50).collect();
    let input = Private::new(&json!({ "RoleArn": role, "RoleSessionName": format!("cove-{}", if who.is_empty() { "person" } else { &who }), "WebIdentityToken": id_token, "DurationSeconds": 3600 }).to_string())?;
    let out = aws(s, &["sts", "assume-role-with-web-identity", "--cli-input-json", &input.url(), "--output", "json"], None, Duration::from_secs(30))?;
    let v: Value = serde_json::from_str(&out).map_err(|_| "AWS gave no keys for the Okta sign-in".to_owned())?;
    keys_of(&v["Credentials"]).ok_or_else(|| "AWS gave no keys for the Okta sign-in".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn okta_endpoints_and_forms() {
        assert_eq!(base("acme.okta.com", ""), "https://acme.okta.com/oauth2/v1");
        assert_eq!(base("https://acme.okta.com/", "default"), "https://acme.okta.com/oauth2/default/v1");
        assert_eq!(form(&[("scope", "openid profile"), ("grant_type", "urn:ietf:params:oauth:grant-type:device_code")]), "scope=openid+profile&grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Adevice_code");
    }
}
