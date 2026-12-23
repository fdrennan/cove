//! Credentials in the person's own AWS Secrets Manager, reached with
//! short-lived keys (operator, 2026-11-29: "credential management must be done
//! through either ndexr secret manager through aws or user's aws secret
//! manager"; "integrate okta login and okta aws credential short leved auth
//! tokens").
//!
//! The AWS CLI on the person's computer does the AWS side, so Cove signs
//! nothing itself. Three ways in, all ending in keys that expire:
//! - Okta in front of IAM Identity Center: `aws sso login --use-device-code`
//!   on a profile Cove writes into its own config file (the person's ~/.aws
//!   stays theirs), then `aws configure export-credentials`;
//! - Okta directly: Okta's device grant (okta.rs), then
//!   `sts assume-role-with-web-identity` with the id token;
//! - a profile already in ~/.aws/config.
//!
//! Nothing secret touches disk: the sign-in setup (names, URLs, ids) is
//! `~/.config/ndexr/cove-aws.json`, and the keys and the values read from
//! Secrets Manager are held in memory. A value bound for AWS goes through a
//! 0600 file that is removed at once, never the command line.

pub(crate) mod gateway;
pub(crate) mod okta;

use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::api::{AwsLogin, AwsSetup, AwsView, DeviceCode, SecretRow};

/// The keys Cove keeps: Claude (a token or an API key), OpenAI, and Posit
/// Connect Cloud (an account and its client credentials, for Publish; operator
/// 2026-12-04: "connect cloud credentials should be managed same way as
/// anthropic, bedrock, etc").
pub const KINDS: [&str; 3] = ["claude", "openai", "posit"];

/// The kinds every run and terminal is given. Posit's credentials go only to
/// a publish (posit_env): an agent has no business holding them.
const RUN_KINDS: [&str; 2] = ["claude", "openai"];

/// Where Publish kept Posit Connect Cloud credentials before Secrets
/// Manager, 0600 (host/posit.rs): moved in from here on request.
pub(crate) fn posit_file() -> PathBuf {
    PathBuf::from(crate::host::home()).join(".config/ndexr/posit-connect-cloud.env")
}

/// The profile name Cove's own config file gives an Identity Center sign-in.
const PROFILE: &str = "cove";

fn setup_file() -> PathBuf {
    PathBuf::from(crate::host::home()).join(".config/ndexr/cove-aws.json")
}

/// Cove's AWS config, for an Identity Center sign-in it set up.
fn config_file() -> PathBuf {
    PathBuf::from(crate::host::home()).join(".config/ndexr/aws/config")
}

pub fn setup() -> AwsSetup {
    std::fs::read(setup_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn region(s: &AwsSetup) -> String {
    if s.region.trim().is_empty() { "us-east-1".into() } else { s.region.trim().to_owned() }
}

pub fn prefix(s: &AwsSetup) -> String {
    if s.prefix.trim().is_empty() { "cove/".into() } else { s.prefix.trim().to_owned() }
}

pub fn secret_name(s: &AwsSetup, kind: &str) -> String {
    format!("{}{kind}", prefix(s))
}

/// The AWS CLI: on PATH, or where its installers put it.
pub fn aws_bin() -> Option<String> {
    let home = crate::host::home();
    std::env::var("PATH")
        .unwrap_or_default()
        .split(':')
        .filter(|d| !d.is_empty())
        .map(|d| format!("{d}/aws"))
        .chain([format!("{home}/.local/bin/aws"), "/usr/local/bin/aws".into(), "/opt/homebrew/bin/aws".into(), "/usr/bin/aws".into()])
        .find(|p| std::path::Path::new(p).is_file())
}

/// Keys from a sign-in. `until`: unix seconds, 0 when AWS did not say.
#[derive(Clone)]
pub(crate) struct Keys {
    id: String,
    secret: String,
    token: String,
    until: u64,
}

static KEYS: Mutex<Option<Keys>> = Mutex::new(None);
static WHO: Mutex<Option<(String, String)>> = Mutex::new(None);
/// A sign-in in progress: the code to show, or why it failed.
static SIGNIN: Mutex<Option<Result<DeviceCode, String>>> = Mutex::new(None);
/// Values read from Secrets Manager, for ten minutes: a key changed in AWS
/// reaches the next run after that.
static VALUES: Mutex<Option<HashMap<String, (Instant, Option<Value>)>>> = Mutex::new(None);

pub(crate) fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn forget_keys() {
    *KEYS.lock().unwrap() = None;
    *WHO.lock().unwrap() = None;
    *VALUES.lock().unwrap() = None;
}

/// How long a read waits on the AWS CLI. Each call is a Python start-up: on
/// 2026-12-16, with the box at load 110 (stack and svbt builds), sts and
/// get-secret-value took 17-29 s, past the old 15-20 s limits, and the
/// Credentials window, asking six of them in a row, spun for minutes.
const AWS_WAIT: Duration = Duration::from_secs(60);

/// Run the AWS CLI as this setup's sign-in. `keys`: act with these instead
/// of a profile. The answer is its output, or its last error line.
fn aws(s: &AwsSetup, args: &[&str], keys: Option<&Keys>, limit: Duration) -> Result<String, String> {
    let bin = aws_bin().ok_or("the AWS CLI is not on this computer")?;
    let mut cmd = Command::new(bin);
    cmd.args(args).env("AWS_PAGER", "").env("AWS_REGION", region(s)).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    profile_env(s, &mut |k, v| {
        cmd.env(k, v);
    });
    if let Some(k) = keys {
        cmd.env_remove("AWS_PROFILE").env("AWS_ACCESS_KEY_ID", &k.id).env("AWS_SECRET_ACCESS_KEY", &k.secret);
        // A profile's long-lived keys have no session token, and an empty one fails.
        if k.token.is_empty() {
            cmd.env_remove("AWS_SESSION_TOKEN");
        } else {
            cmd.env("AWS_SESSION_TOKEN", &k.token);
        }
    }
    let (ok, out, err) = run(cmd, limit)?;
    if ok {
        Ok(out)
    } else {
        Err(last_line(&err).unwrap_or_else(|| "the AWS CLI failed with no message".into()))
    }
}

/// The profile a setup acts as, for the CLI and for anything Cove starts.
fn profile_env(s: &AwsSetup, set: &mut dyn FnMut(&str, String)) {
    match &s.login {
        AwsLogin::IdentityCenter { .. } => {
            set("AWS_CONFIG_FILE", config_file().display().to_string());
            set("AWS_PROFILE", PROFILE.into());
        }
        AwsLogin::Profile { name } => set("AWS_PROFILE", name.clone()),
        AwsLogin::Okta { .. } | AwsLogin::None => {}
    }
}

fn last_line(s: &str) -> Option<String> {
    s.lines().map(str::trim).filter(|l| !l.is_empty()).last().map(str::to_owned)
}

/// Run to the end or to `limit`, then kill it: (succeeded, stdout, stderr).
fn run(mut cmd: Command, limit: Duration) -> Result<(bool, String, String), String> {
    let mut child = cmd.spawn().map_err(|e| format!("could not start the AWS CLI: {e}"))?;
    let (mut o, mut e) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let out = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = o.read_to_string(&mut s);
        s
    });
    let err = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = e.read_to_string(&mut s);
        s
    });
    let start = Instant::now();
    let status = loop {
        if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
            break st;
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("the AWS CLI did not answer within {} s", limit.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    Ok((status.success(), out.join().unwrap_or_default(), err.join().unwrap_or_default()))
}

/// A 0600 file holding `text`, removed when dropped: how a value reaches the
/// AWS CLI (`file://`) without being on its command line.
pub(crate) struct Private(PathBuf);

impl Private {
    pub(crate) fn new(text: &str) -> Result<Self, String> {
        let dir = PathBuf::from(crate::host::home()).join(".cache/cove/private");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let p = dir.join(format!("{}-{}.json", std::process::id(), rand_tag()));
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let mut f = o.open(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        std::io::Write::write_all(&mut f, text.as_bytes()).map_err(|e| e.to_string())?;
        Ok(Private(p))
    }

    pub(crate) fn url(&self) -> String {
        format!("file://{}", self.0.display())
    }
}

impl Drop for Private {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn rand_tag() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    format!("{:016x}", h.finish())
}

/// Unix seconds from AWS's times: "2026-11-29T22:13:14Z",
/// "2026-11-29T22:13:14+00:00", "2026-11-29T22:13:14.123000+00:00".
pub(crate) fn unix_of(t: &str) -> Option<u64> {
    let t = t.trim();
    let (date, rest) = t.split_once('T')?;
    let mut d = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let clock: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == ':').collect();
    let mut c = clock.split(':').map(|p| p.parse::<i64>().ok());
    let (hh, mm, ss) = (c.next()??, c.next()??, c.next().flatten().unwrap_or(0));
    let zone = rest.trim_start_matches(|c: char| c.is_ascii_digit() || c == ':' || c == '.');
    let offset = match zone {
        "" | "Z" | "z" => 0,
        z => {
            let sign = if z.starts_with('-') { -1 } else { 1 };
            let mut p = z[1..].split(':').map(|p| p.parse::<i64>().ok());
            sign * (p.next()?? * 3600 + p.next().flatten().unwrap_or(0) * 60)
        }
    };
    // Days from the civil date (Howard Hinnant's algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from(days * 86_400 + hh * 3600 + mm * 60 + ss - offset).ok()
}

/// Keys from `aws configure export-credentials` (or STS's Credentials).
fn keys_of(v: &Value) -> Option<Keys> {
    let s = |k: &str| v[k].as_str().map(str::to_owned);
    Some(Keys {
        id: s("AccessKeyId")?,
        secret: s("SecretAccessKey")?,
        token: s("SessionToken").unwrap_or_default(),
        until: s("Expiration").as_deref().and_then(unix_of).unwrap_or(0),
    })
}

/// Keys good for five more minutes at least: kept ones, or fresh ones from
/// the sign-in (an Identity Center or Okta session renews them unasked).
pub(crate) fn keys(s: &AwsSetup) -> Result<Keys, String> {
    if let Some(k) = KEYS.lock().unwrap().clone() {
        if k.until == 0 || k.until > now() + 300 {
            return Ok(k);
        }
    }
    let k = match &s.login {
        AwsLogin::None => return Err("no AWS sign-in is set up".into()),
        AwsLogin::Okta { .. } => okta::renew(s)?,
        AwsLogin::IdentityCenter { .. } | AwsLogin::Profile { .. } => {
            let out = aws(s, &["configure", "export-credentials", "--format", "process"], None, AWS_WAIT).map_err(|e| signin_words(&e))?;
            let v: Value = serde_json::from_str(&out).map_err(|_| "the AWS CLI gave no keys".to_owned())?;
            keys_of(&v).ok_or("the AWS CLI gave no keys")?
        }
    };
    *KEYS.lock().unwrap() = Some(k.clone());
    Ok(k)
}

/// An expired or missing SSO session, said as what to do.
fn signin_words(e: &str) -> String {
    let l = e.to_ascii_lowercase();
    if l.contains("token") && (l.contains("expired") || l.contains("refresh")) || l.contains("sso session") || l.contains("error loading sso token") {
        "Signed out of AWS: sign in again".into()
    } else {
        e.to_owned()
    }
}

pub(crate) fn set_keys(k: Keys) {
    *KEYS.lock().unwrap() = Some(k);
    *WHO.lock().unwrap() = None;
    *VALUES.lock().unwrap() = None;
}

pub(crate) fn set_waiting(code: DeviceCode) {
    *SIGNIN.lock().unwrap() = Some(Ok(code));
}

fn identity(s: &AwsSetup, k: &Keys) -> Result<(String, String), String> {
    if let Some(w) = WHO.lock().unwrap().clone() {
        return Ok(w);
    }
    let out = aws(s, &["sts", "get-caller-identity", "--output", "json"], Some(k), AWS_WAIT)?;
    let v: Value = serde_json::from_str(&out).map_err(|e| e.to_string())?;
    let w = (v["Arn"].as_str().unwrap_or("").to_owned(), v["Account"].as_str().unwrap_or("").to_owned());
    *WHO.lock().unwrap() = Some(w.clone());
    Ok(w)
}

/// Save the sign-in setup; an Identity Center one also gets its profile in
/// Cove's own AWS config file.
pub fn save(new: &AwsSetup) -> Result<(), String> {
    let mut s = new.clone();
    for v in [&mut s.region, &mut s.prefix, &mut s.bedrock_model] {
        *v = v.trim().to_owned();
    }
    match &mut s.login {
        AwsLogin::IdentityCenter { start_url, sso_region, account_id, role } => {
            for v in [&mut *start_url, &mut *sso_region, &mut *account_id, &mut *role] {
                *v = v.trim().to_owned();
            }
            if !start_url.starts_with("https://") {
                return Err("the AWS access portal URL starts with https:// (https://<name>.awsapps.com/start)".into());
            }
            if account_id.len() != 12 || !account_id.chars().all(|c| c.is_ascii_digit()) {
                return Err("an AWS account id is 12 digits".into());
            }
            if role.is_empty() || sso_region.is_empty() {
                return Err("the role (permission set) and the portal's region are both needed".into());
            }
            let f = config_file();
            std::fs::create_dir_all(f.parent().unwrap()).map_err(|e| e.to_string())?;
            std::fs::write(&f, identity_center_config(start_url, sso_region, account_id, role, &region(new))).map_err(|e| format!("{}: {e}", f.display()))?;
        }
        AwsLogin::Okta { domain, client_id, auth_server, role_arn } => {
            for v in [&mut *domain, &mut *client_id, &mut *auth_server, &mut *role_arn] {
                *v = v.trim().to_owned();
            }
            if domain.is_empty() || client_id.is_empty() {
                return Err("the Okta domain and the app's client id are both needed".into());
            }
            if !role_arn.starts_with("arn:aws") || !role_arn.contains(":role/") {
                return Err("the role is an IAM role ARN (arn:aws:iam::<account>:role/<name>)".into());
            }
        }
        AwsLogin::Profile { name } => {
            *name = name.trim().to_owned();
            if name.is_empty() {
                return Err("pick a profile".into());
            }
        }
        AwsLogin::None => {}
    }
    if !s.prefix.is_empty() && !s.prefix.chars().all(|c| c.is_ascii_alphanumeric() || "/_+=.@-".contains(c)) {
        return Err("a secret name prefix has letters, digits and / _ + = . @ - only".into());
    }
    let f = setup_file();
    std::fs::create_dir_all(f.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&f, serde_json::to_vec_pretty(&s).map_err(|e| e.to_string())?).map_err(|e| format!("{}: {e}", f.display()))?;
    forget_keys();
    *SIGNIN.lock().unwrap() = None;
    okta::forget();
    Ok(())
}

pub(crate) fn identity_center_config(start_url: &str, sso_region: &str, account_id: &str, role: &str, region: &str) -> String {
    format!(
        "# Written by Cove for its AWS sign-in (Okta through IAM Identity Center).\n\
         [profile {PROFILE}]\nsso_session = {PROFILE}\nsso_account_id = {account_id}\nsso_role_name = {role}\nregion = {region}\n\n\
         [sso-session {PROFILE}]\nsso_start_url = {start_url}\nsso_region = {sso_region}\nsso_registration_scopes = sso:account:access\n"
    )
}

/// The URL and code `aws sso login --use-device-code --no-browser` prints:
/// the URL that fills the code in when there is one.
pub(crate) fn device_code_in(text: &str) -> Option<DeviceCode> {
    let urls: Vec<&str> = text.split_whitespace().filter(|w| w.starts_with("https://")).collect();
    let url = urls.iter().find(|u| u.contains("user_code=")).or(urls.first())?;
    let code = text.split_whitespace().find(|w| {
        let b = w.as_bytes();
        b.len() == 9 && b[4] == b'-' && b.iter().enumerate().all(|(i, c)| i == 4 || c.is_ascii_uppercase() || c.is_ascii_digit())
    })?;
    Some(DeviceCode { url: (*url).to_owned(), code: code.to_owned() })
}

/// Start signing in, in the background: the next status shows the code.
pub fn sign_in() -> Result<(), String> {
    let s = setup();
    forget_keys();
    *SIGNIN.lock().unwrap() = None;
    match &s.login {
        AwsLogin::None => Err("set up an AWS sign-in first".into()),
        AwsLogin::Okta { .. } => {
            std::thread::spawn(move || {
                if let Err(e) = okta::device_flow(&s) {
                    *SIGNIN.lock().unwrap() = Some(Err(e));
                }
            });
            Ok(())
        }
        AwsLogin::IdentityCenter { .. } | AwsLogin::Profile { .. } => {
            let bin = aws_bin().ok_or("the AWS CLI is not on this computer")?;
            let mut cmd = Command::new(bin);
            cmd.args(["sso", "login", "--use-device-code", "--no-browser"]).env("AWS_PAGER", "").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
            profile_env(&s, &mut |k, v| {
                cmd.env(k, v);
            });
            let mut child = cmd.spawn().map_err(|e| format!("could not start the AWS CLI: {e}"))?;
            let mut out = child.stdout.take().unwrap();
            let mut err = child.stderr.take().unwrap();
            std::thread::spawn(move || {
                // The code comes a line at a time; show it as soon as it is whole.
                let mut seen = String::new();
                let mut buf = [0u8; 512];
                while let Ok(n) = out.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    seen.push_str(&String::from_utf8_lossy(&buf[..n]));
                    if let Some(c) = device_code_in(&seen) {
                        set_waiting(c);
                    }
                }
                let mut e = String::new();
                let _ = err.read_to_string(&mut e);
                // Ten minutes is as long as AWS keeps a device code.
                let ok = child.wait().is_ok_and(|s| s.success());
                *SIGNIN.lock().unwrap() = if ok { None } else { Some(Err(last_line(&e).or_else(|| last_line(&seen)).unwrap_or_else(|| "the AWS sign-in did not finish".into()))) };
                forget_keys();
            });
            Ok(())
        }
    }
}

pub fn sign_out() {
    let s = setup();
    if matches!(s.login, AwsLogin::IdentityCenter { .. }) {
        let _ = aws(&s, &["sso", "logout"], None, Duration::from_secs(20));
    }
    okta::forget();
    forget_keys();
    *SIGNIN.lock().unwrap() = None;
}

// ── Secrets Manager ──────────────────────────────────────────────────────────

/// A kind's value as kept: one JSON object of the variables it sets, the
/// shape the platform keeps `<email>-claude` in.
pub(crate) fn value_for(kind: &str, raw: &str) -> Result<Value, String> {
    let t = raw.trim();
    match kind {
        "claude" if t.starts_with("sk-ant-oat") => Ok(json!({ "CLAUDE_CODE_OAUTH_TOKEN": t })),
        "claude" if t.starts_with("sk-ant-api") => Ok(json!({ "ANTHROPIC_API_KEY": t })),
        "claude" => Err("that is neither an Anthropic API key (sk-ant-api…) nor a Claude token (sk-ant-oat…)".into()),
        "openai" if t.starts_with("sk-") && t.len() <= 400 && t.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c)) => Ok(json!({ "OPENAI_API_KEY": t })),
        "openai" => Err("that is not an OpenAI API key (sk-…)".into()),
        // {"account", "client_id", "client_secret"}, as the Credentials row
        // and Publish's form send them.
        "posit" => {
            let o: Value = serde_json::from_str(t).map_err(|_| "Posit Connect Cloud needs the account, the client ID and the secret".to_owned())?;
            let f = |k: &str| o.get(k).and_then(Value::as_str).map(str::trim).unwrap_or("").to_owned();
            let (account, id, secret) = (f("account"), f("client_id"), f("client_secret"));
            if account.is_empty() || !account.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) {
                return Err("the account name is the one connect.posit.cloud/whoami shows: letters, digits, - _ and . only".into());
            }
            if id.is_empty() || secret.is_empty() || [&id, &secret].iter().any(|v| v.chars().any(|c| c.is_whitespace() || c == '\'')) {
                return Err("paste the client ID and the secret as Posit shows them (login.posit.cloud/identity/credentials), one in each box".into());
            }
            Ok(json!({ "CONNECT_CLOUD_ACCOUNT": account, "CONNECT_CLOUD_CLIENT_ID": id, "CONNECT_CLOUD_CLIENT_SECRET": secret }))
        }
        k => Err(format!("Cove keeps no {k} key")),
    }
}

fn the_value(v: &Value) -> Option<&str> {
    v.as_object()?.values().find_map(|x| x.as_str()).filter(|s| !s.is_empty())
}

/// A kept value as the Credentials row shows it: the key masked, and for
/// Posit the account by name with its secret masked.
fn shown(v: &Value) -> String {
    match (v.get("CONNECT_CLOUD_ACCOUNT").and_then(Value::as_str), v.get("CONNECT_CLOUD_CLIENT_SECRET").and_then(Value::as_str)) {
        (Some(a), Some(sec)) => format!("{a} · {}", masked(sec)),
        _ => the_value(v).map(masked).unwrap_or_default(),
    }
}

pub(crate) fn masked(v: &str) -> String {
    let n = v.chars().count();
    if n <= 12 {
        return "…".repeat(1);
    }
    let head: String = v.chars().take(8).collect();
    let tail: String = v.chars().skip(n - 4).collect();
    format!("{head}…{tail}")
}

/// A kept value: from memory within ten minutes, else from AWS. None: not
/// kept. `fresh`: ask AWS whatever memory holds.
fn get(s: &AwsSetup, kind: &str, fresh: bool) -> Result<Option<Value>, String> {
    if !fresh {
        if let Some((at, v)) = VALUES.lock().unwrap().as_ref().and_then(|m| m.get(kind).cloned()) {
            if at.elapsed() < Duration::from_secs(600) {
                return Ok(v);
            }
        }
    }
    let read = keys(s).and_then(|k| aws(s, &["secretsmanager", "get-secret-value", "--secret-id", &secret_name(s, kind), "--query", "SecretString", "--output", "text"], Some(&k), AWS_WAIT));
    let v = match read {
        Ok(out) => Some(serde_json::from_str::<Value>(out.trim()).map_err(|_| format!("{} is not the JSON Cove keeps", secret_name(s, kind)))?),
        Err(e) if e.contains("ResourceNotFoundException") || e.contains("marked for deletion") => None,
        Err(e) => {
            // Signed out or unreachable: said as "not kept" for a minute, so
            // a status asked every few seconds does not wait on AWS each time.
            if let Some(at) = Instant::now().checked_sub(Duration::from_secs(540)) {
                VALUES.lock().unwrap().get_or_insert_with(HashMap::new).insert(kind.to_owned(), (at, None));
            }
            return Err(e);
        }
    };
    VALUES.lock().unwrap().get_or_insert_with(HashMap::new).insert(kind.to_owned(), (Instant::now(), v.clone()));
    Ok(v)
}

fn put(s: &AwsSetup, kind: &str, v: &Value) -> Result<(), String> {
    let k = keys(s)?;
    let name = secret_name(s, kind);
    let body = Private::new(&v.to_string())?;
    let url = body.url();
    let update = |k: &Keys| aws(s, &["secretsmanager", "put-secret-value", "--secret-id", &name, "--secret-string", &url], Some(k), AWS_WAIT);
    match update(&k) {
        Ok(_) => {}
        Err(e) if e.contains("ResourceNotFoundException") => {
            aws(s, &["secretsmanager", "create-secret", "--name", &name, "--description", &format!("Cove: the {kind} key"), "--secret-string", &url], Some(&k), AWS_WAIT)?;
        }
        // Removed in Cove within the last seven days: bring it back, then write.
        Err(e) if e.contains("marked for deletion") || e.contains("scheduled for deletion") => {
            aws(s, &["secretsmanager", "restore-secret", "--secret-id", &name], Some(&k), AWS_WAIT)?;
            update(&k)?;
        }
        Err(e) => return Err(e),
    }
    VALUES.lock().unwrap().get_or_insert_with(HashMap::new).insert(kind.to_owned(), (Instant::now(), Some(v.clone())));
    Ok(())
}

/// Keep a key once it is checked with whoever issued it.
pub fn store(kind: &str, raw: &str) -> Result<String, String> {
    let s = setup();
    let v = value_for(kind, raw)?;
    match kind {
        "openai" => crate::host::localagent::codex::check(raw.trim())?,
        "claude" => crate::host::localagent::check_claude(raw.trim())?,
        // Posit has no check that does not publish: its first Publish is it.
        _ => {}
    }
    put(&s, kind, &v)?;
    Ok(format!("Kept in Secrets Manager as {}.", secret_name(&s, kind)))
}

/// Removed with AWS's seven-day recovery window, so a mistake can be undone
/// (storing the same kind again within it brings it back).
pub fn remove(kind: &str) -> Result<String, String> {
    if !KINDS.contains(&kind) {
        return Err(format!("Cove keeps no {kind} key"));
    }
    let s = setup();
    let k = keys(&s)?;
    let name = secret_name(&s, kind);
    match aws(&s, &["secretsmanager", "delete-secret", "--secret-id", &name, "--recovery-window-in-days", "7"], Some(&k), AWS_WAIT) {
        Ok(_) => {}
        Err(e) if e.contains("ResourceNotFoundException") => {}
        Err(e) => return Err(e),
    }
    VALUES.lock().unwrap().get_or_insert_with(HashMap::new).insert(kind.to_owned(), (Instant::now(), None));
    Ok(format!("Removed {name}; AWS can restore it for seven days."))
}

/// The key a file on this computer holds for `kind`, as Cove kept it before.
fn on_disk(kind: &str) -> Option<String> {
    match kind {
        "claude" => crate::host::localagent::saved_token().map(|(_, v)| v),
        "openai" => crate::host::localagent::codex::saved_key(),
        "posit" => {
            let vars = crate::host::apps::read_env(&std::fs::read_to_string(posit_file()).ok()?);
            let f = |k: &str| vars.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
            Some(json!({ "account": f("CONNECT_CLOUD_ACCOUNT"), "client_id": f("CONNECT_CLOUD_CLIENT_ID"), "client_secret": f("CONNECT_CLOUD_CLIENT_SECRET") }).to_string())
        }
        _ => None,
    }
}

/// Posit Connect Cloud's three variables for a publish, from Secrets Manager
/// when kept there, else from the file Publish kept them in before. None:
/// not connected.
pub fn posit_env() -> Option<Vec<(String, String)>> {
    let s = setup();
    let kept = if s.login != AwsLogin::None { get(&s, "posit", false).ok().flatten() } else { None };
    let v = kept.or_else(|| on_disk("posit").and_then(|raw| value_for("posit", &raw).ok()))?;
    Some(v.as_object()?.iter().filter_map(|(k, x)| Some((k.clone(), x.as_str()?.to_owned()))).collect())
}

/// The Posit Connect Cloud account's name, "" when none is kept. Cheap to
/// ask every frame: Secrets Manager's answer is held ten minutes (VALUES).
pub fn posit_account() -> String {
    posit_env().and_then(|v| v.into_iter().find(|(k, _)| k == "CONNECT_CLOUD_ACCOUNT").map(|(_, a)| a)).unwrap_or_default()
}

/// Keep Posit Connect Cloud's account and client credentials: in Secrets
/// Manager when the person is signed in to AWS (and the old file, if any,
/// deleted once read back), else 0600 in their home as before, so a server
/// without AWS can still publish.
pub fn keep_posit(account: &str, client_id: &str, client_secret: &str) -> Result<String, String> {
    let raw = json!({ "account": account, "client_id": client_id, "client_secret": client_secret }).to_string();
    let v = value_for("posit", &raw)?;
    let s = setup();
    if s.login != AwsLogin::None && keys(&s).is_ok() {
        put(&s, "posit", &v)?;
        if matches!(get(&s, "posit", true), Ok(Some(back)) if back == v) {
            let _ = std::fs::remove_file(posit_file());
        }
        return Ok(format!("Kept in Secrets Manager as {}.", secret_name(&s, "posit")));
    }
    let o = v.as_object().ok_or("not an object")?;
    let text = format!(
        "# Posit Connect Cloud, for Cove's Publish (host/posit.rs). From login.posit.cloud/identity/credentials.\n# Sign in to AWS in Credentials and connections to keep it in Secrets Manager instead.\n{}",
        o.iter().map(|(k, x)| format!("{k}={}\n", crate::api::shell_quote(x.as_str().unwrap_or("")))).collect::<String>()
    );
    let f = posit_file();
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    // Made 0600 before the secret is in it.
    std::fs::write(&f, b"").map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
    }
    std::fs::write(&f, text).map_err(|e| e.to_string())?;
    Ok("Kept on this computer (0600); sign in to AWS in Credentials and connections (the key at the top right) to keep it in Secrets Manager.".into())
}

/// Forget Posit Connect Cloud: the file, and the secret when one is kept.
pub fn forget_posit() -> Result<String, String> {
    let _ = std::fs::remove_file(posit_file());
    if holds("posit") {
        return remove("posit");
    }
    Ok("Forgotten.".into())
}

/// Into Secrets Manager, read back, and only then the file deleted.
pub fn move_in(kind: &str) -> Result<String, String> {
    let s = setup();
    let raw = on_disk(kind).ok_or("no key for that is kept on this computer")?;
    let v = value_for(kind, &raw)?;
    put(&s, kind, &v)?;
    match get(&s, kind, true)? {
        Some(back) if back == v => {}
        _ => return Err("Secrets Manager did not give the same key back, so the file is kept".into()),
    }
    match kind {
        "claude" => crate::host::localagent::forget_token()?,
        "posit" => {
            let _ = std::fs::remove_file(posit_file());
        }
        _ => crate::host::localagent::codex::forget(),
    }
    Ok(format!("Moved into Secrets Manager as {}; the file on this computer is deleted.", secret_name(&s, kind)))
}

// ── what runs get ────────────────────────────────────────────────────────────

/// The environment a run or a terminal gets from the person's AWS: the kept
/// keys, AWS itself (terminals always; agents when allowed, or when Claude
/// runs on Bedrock), and Bedrock. Empty when no sign-in is set up or it has
/// lapsed: a run then goes on whatever else it has.
pub fn env_for(agent: bool) -> Vec<(String, String)> {
    let s = setup();
    if s.login == AwsLogin::None {
        return Vec::new();
    }
    let mut out = Vec::new();
    for kind in RUN_KINDS {
        if let Ok(Some(v)) = get(&s, kind, false) {
            for (k, x) in v.as_object().into_iter().flatten() {
                if let Some(x) = x.as_str() {
                    out.push((k.clone(), x.to_owned()));
                    if k == "OPENAI_API_KEY" {
                        out.push(("CODEX_API_KEY".into(), x.to_owned()));
                    }
                }
            }
        }
    }
    let bedrock = agent && !s.bedrock_model.is_empty();
    if !agent || s.agents_use_aws || bedrock {
        out.push(("AWS_REGION".into(), region(&s)));
        match &s.login {
            // A profile renews its own keys, so a long run outlives the first ones.
            AwsLogin::IdentityCenter { .. } | AwsLogin::Profile { .. } => profile_env(&s, &mut |k, v| out.push((k.to_owned(), v))),
            _ => {
                if let Ok(k) = keys(&s) {
                    out.extend([("AWS_ACCESS_KEY_ID".into(), k.id), ("AWS_SECRET_ACCESS_KEY".into(), k.secret)]);
                    if !k.token.is_empty() {
                        out.push(("AWS_SESSION_TOKEN".into(), k.token));
                    }
                }
            }
        }
    }
    if bedrock {
        out.push(("CLAUDE_CODE_USE_BEDROCK".into(), "1".into()));
        out.push(("ANTHROPIC_MODEL".into(), s.bedrock_model.clone()));
    }
    out
}

/// What a turn picked on Bedrock runs with: the AWS sign-in (checked now, so
/// a signed-out one says what to do), its region, and Claude Code told to use
/// Bedrock. The model is the turn's own (localagent.rs).
pub fn bedrock_env() -> Result<Vec<(String, String)>, String> {
    let s = setup();
    if s.login == AwsLogin::None {
        return Err("Bedrock runs on your own AWS: sign in first in Credentials and connections (the key at the top right) (an AWS profile on this computer, or Okta)".into());
    }
    keys(&s).map_err(|e| format!("Bedrock: {}", signin_words(&e)))?;
    let mut out = vec![("AWS_REGION".to_owned(), region(&s)), ("CLAUDE_CODE_USE_BEDROCK".to_owned(), "1".to_owned())];
    match &s.login {
        AwsLogin::IdentityCenter { .. } | AwsLogin::Profile { .. } => profile_env(&s, &mut |k, v| out.push((k.to_owned(), v))),
        _ => {
            let k = keys(&s)?;
            out.extend([("AWS_ACCESS_KEY_ID".to_owned(), k.id), ("AWS_SECRET_ACCESS_KEY".to_owned(), k.secret)]);
            if !k.token.is_empty() {
                out.push(("AWS_SESSION_TOKEN".to_owned(), k.token));
            }
        }
    }
    Ok(out)
}

/// One Bedrock Converse call on the person's sign-in (gateway.rs): the input
/// through a 0600 file, as every value bound for AWS goes.
pub(crate) fn converse(input: &Value, limit: Duration) -> Result<Value, String> {
    let s = setup();
    if s.login == AwsLogin::None {
        return Err("Bedrock runs on your own AWS: sign in first in Credentials and connections (the key at the top right)".into());
    }
    let k = keys(&s).map_err(|e| signin_words(&e))?;
    let f = Private::new(&input.to_string())?;
    // A profile signs its own calls (and renews); Okta's keys are passed.
    let with = matches!(s.login, AwsLogin::Okta { .. }).then_some(&k);
    let out = aws(&s, &["bedrock-runtime", "converse", "--cli-input-json", &f.url(), "--output", "json"], with, limit)?;
    serde_json::from_str(&out).map_err(|_| "Bedrock gave no answer".to_owned())
}

/// The inference profiles this account can call (offered.rs). None: not
/// signed in to AWS, or it would not say.
pub(crate) fn inference_profiles() -> Option<Vec<String>> {
    let s = setup();
    if s.login == AwsLogin::None {
        return None;
    }
    let k = keys(&s).ok()?;
    let with = matches!(s.login, AwsLogin::Okta { .. }).then_some(&k);
    let out = aws(&s, &["bedrock", "list-inference-profiles", "--query", "inferenceProfileSummaries[?status=='ACTIVE'].inferenceProfileId", "--output", "json"], with, Duration::from_secs(20)).ok()?;
    serde_json::from_str(&out).ok()
}

/// The Bedrock model id Claude runs as, when it runs on Bedrock.
pub fn bedrock_model() -> Option<String> {
    let s = setup();
    (s.login != AwsLogin::None && !s.bedrock_model.is_empty()).then_some(s.bedrock_model)
}

/// A key of this kind is kept in Secrets Manager (from memory if read lately).
pub fn holds(kind: &str) -> bool {
    let s = setup();
    s.login != AwsLogin::None && matches!(get(&s, kind, false), Ok(Some(_)))
}

/// A value kept beside the keys under `kind`, for a part of Cove that keeps
/// its own shape (broadcast/keys.rs). None: not signed in to AWS, or not kept.
#[cfg(target_os = "linux")]
pub(crate) fn kept(kind: &str) -> Option<Value> {
    let s = setup();
    if s.login == AwsLogin::None {
        return None;
    }
    get(&s, kind, false).ok().flatten()
}

/// Keep one. None: not signed in to AWS, so the caller keeps it itself.
#[cfg(target_os = "linux")]
pub(crate) fn keep(kind: &str, v: &Value) -> Option<Result<(), String>> {
    let s = setup();
    (s.login != AwsLogin::None && keys(&s).is_ok()).then(|| put(&s, kind, v))
}

// ── the view ─────────────────────────────────────────────────────────────────

static CLI: Mutex<Option<(String, Vec<String>)>> = Mutex::new(None);

fn cli_and_profiles() -> (String, Vec<String>) {
    if let Some(c) = CLI.lock().unwrap().clone() {
        return c;
    }
    let s = AwsSetup::default();
    let version = aws(&s, &["--version"], None, AWS_WAIT).map(|v| v.split_whitespace().next().unwrap_or("").to_owned()).unwrap_or_default();
    let profiles = if version.is_empty() { Vec::new() } else { aws(&s, &["configure", "list-profiles"], None, AWS_WAIT).unwrap_or_default().lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect() };
    let c = (version, profiles);
    if !c.0.is_empty() {
        *CLI.lock().unwrap() = Some(c.clone());
    }
    c
}

pub fn view(note: String) -> AwsView {
    let s = setup();
    let (cli, profiles) = cli_and_profiles();
    let mut v = AwsView { cli, profiles, setup: s.clone(), note, ..Default::default() };
    match SIGNIN.lock().unwrap().clone() {
        Some(Ok(code)) => v.pending = Some(code),
        Some(Err(e)) => v.error = e,
        None => {}
    }
    if s.login != AwsLogin::None && !v.cli.is_empty() && v.pending.is_none() {
        match keys(&s).and_then(|k| identity(&s, &k).map(|w| (k, w))) {
            Ok((k, (who, account))) => {
                v.signed_in = true;
                v.who = who;
                v.account = account;
                v.expires_in = k.until.saturating_sub(now());
            }
            Err(e) if v.error.is_empty() => v.error = signin_words(&e),
            Err(_) => {}
        }
    }
    // The kinds are read at once, not one after another: three AWS CLI
    // start-ups in a row were most of the window's wait (2026-12-16).
    let held: Vec<Option<Value>> = if v.signed_in {
        let setup = &s;
        std::thread::scope(|sc| {
            let hs: Vec<_> = KINDS.iter().map(|kind| sc.spawn(move || get(setup, kind, false).ok().flatten())).collect();
            hs.into_iter().map(|h| h.join().ok().flatten()).collect()
        })
    } else {
        vec![None; KINDS.len()]
    };
    v.secrets = KINDS
        .iter()
        .zip(held)
        .map(|(kind, held)| {
            SecretRow {
                kind: (*kind).into(),
                name: secret_name(&s, kind),
                stored: held.is_some(),
                masked: held.as_ref().map(shown).unwrap_or_default(),
                on_disk: on_disk(kind).is_some(),
            }
        })
        .collect();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aws_times_read_as_unix_seconds() {
        assert_eq!(unix_of("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(unix_of("2026-11-29T22:13:14Z"), Some(1_795_990_394));
        assert_eq!(unix_of("2026-11-29T22:13:14+00:00"), Some(1_795_990_394));
        assert_eq!(unix_of("2026-11-29T22:13:14.123000+00:00"), Some(1_795_990_394));
        assert_eq!(unix_of("2026-11-29T23:13:14+01:00"), Some(1_795_990_394));
        assert_eq!(unix_of("2024-02-29T00:00:00Z"), Some(1_709_164_800));
        assert_eq!(unix_of("soon"), None);
    }

    #[test]
    fn the_device_code_is_found_in_what_aws_prints() {
        let printed = "Browser will not be automatically opened.\nPlease visit the following URL:\n\nhttps://device.sso.us-east-1.amazonaws.com/\n\nThen enter the code:\n\nWDDD-HRQV\n\nAlternatively, you may visit the following URL which will autofill the code upon loading:\nhttps://device.sso.us-east-1.amazonaws.com/?user_code=WDDD-HRQV\n";
        let c = device_code_in(printed).unwrap();
        assert_eq!(c.code, "WDDD-HRQV");
        assert_eq!(c.url, "https://device.sso.us-east-1.amazonaws.com/?user_code=WDDD-HRQV");
        // Half printed: no code yet, so nothing to show.
        assert!(device_code_in("Please visit the following URL:\n\nhttps://device.sso.us-east-1.amazonaws.com/\n").is_none());
    }

    #[test]
    fn kept_values_take_the_shape_the_platform_uses() {
        assert_eq!(value_for("claude", " sk-ant-oat01-abc ").unwrap(), json!({ "CLAUDE_CODE_OAUTH_TOKEN": "sk-ant-oat01-abc" }));
        assert_eq!(value_for("claude", "sk-ant-api03-abc").unwrap(), json!({ "ANTHROPIC_API_KEY": "sk-ant-api03-abc" }));
        assert_eq!(value_for("openai", "sk-proj-abc_1").unwrap(), json!({ "OPENAI_API_KEY": "sk-proj-abc_1" }));
        // A low-entropy stand-in: GitGuardian read the earlier test value under
        // client_secret as a real secret in the public mirror (commit e872c43,
        // 2026-12-04). ggignore
        let posit = value_for("posit", r#"{"account":" freddy ","client_id":"abc","client_secret":"aaaa-bbbb-cccc-dddd"}"#).unwrap(); // ggignore
        assert_eq!(posit, json!({ "CONNECT_CLOUD_ACCOUNT": "freddy", "CONNECT_CLOUD_CLIENT_ID": "abc", "CONNECT_CLOUD_CLIENT_SECRET": "aaaa-bbbb-cccc-dddd" })); // ggignore
        assert_eq!(shown(&posit), "freddy · aaaa-bbb…dddd");
        assert!(value_for("posit", r#"{"account":"a b","client_id":"x","client_secret":"y"}"#).is_err());
        assert!(!RUN_KINDS.contains(&"posit"));
        assert!(value_for("openai", "sk-has space").is_err());
        assert!(value_for("claude", "sk-proj-abc").is_err());
        assert!(value_for("aws", "AKIA").is_err());
    }

    #[test]
    fn a_view_never_carries_a_value() {
        // Built in two parts: written whole, the fake key looks like a real one
        // to public-push.sh's credential gate, which held 0.1.46 off GitHub.
        let secret = format!("sk-ant-{}", "oat01-abcdefghijklmnopqrstuvwxyz");
        let secret = secret.as_str();
        let row = SecretRow { kind: "claude".into(), name: "cove/claude".into(), stored: true, masked: masked(secret), on_disk: false };
        let text = serde_json::to_string(&AwsView { secrets: vec![row], ..Default::default() }).unwrap();
        assert!(!text.contains(secret));
        assert!(text.contains("sk-ant-o…wxyz"));
        assert_eq!(masked("short"), "…");
    }

    #[test]
    fn names_and_the_identity_center_profile() {
        let s = AwsSetup::default();
        assert_eq!(secret_name(&s, "openai"), "cove/openai");
        assert_eq!(region(&s), "us-east-1");
        let s = AwsSetup { prefix: "team/cove-".into(), region: "eu-west-1".into(), ..Default::default() };
        assert_eq!(secret_name(&s, "claude"), "team/cove-claude");
        let c = identity_center_config("https://acme.awsapps.com/start", "us-east-1", "123456789012", "Developer", "eu-west-1");
        assert!(c.contains("[profile cove]\nsso_session = cove\nsso_account_id = 123456789012\nsso_role_name = Developer\nregion = eu-west-1"));
        assert!(c.contains("[sso-session cove]\nsso_start_url = https://acme.awsapps.com/start\nsso_region = us-east-1"));
    }

    #[test]
    fn an_old_setup_file_and_an_okta_one_read() {
        let s: AwsSetup = serde_json::from_str("{}").unwrap();
        assert_eq!(s.login, AwsLogin::None);
        let s: AwsSetup = serde_json::from_str(r#"{"login":{"via":"okta","domain":"acme.okta.com","client_id":"0oa1","auth_server":"","role_arn":"arn:aws:iam::123456789012:role/Cove"}}"#).unwrap();
        assert!(matches!(s.login, AwsLogin::Okta { .. }));
    }

    /// Against this machine's AWS, read only: the profile's keys, who they
    /// act as, and a secret that is not there reading as "not kept".
    #[test]
    #[ignore]
    fn live_profile_reads_keys_identity_and_a_missing_secret() {
        let s = AwsSetup { login: AwsLogin::Profile { name: "default".into() }, prefix: format!("cove-test-{}/", now()), ..Default::default() };
        let k = keys(&s).unwrap();
        let (arn, account) = identity(&s, &k).unwrap();
        assert!(arn.starts_with("arn:aws"), "{arn}");
        assert_eq!(account.len(), 12);
        assert_eq!(get(&s, "openai", true).unwrap(), None);
        println!("signed in as {arn}");
    }

    /// End to end against this machine's AWS, on a throwaway secret only
    /// (operator approved 2026-11-30): a fake key kept in a file under a
    /// scratch HOME is moved in, read back, removed (seven-day window), kept
    /// again (restored), and the secret force-deleted at the end.
    #[test]
    #[ignore]
    fn live_throwaway_secret_moves_in_reads_back_and_goes() {
        let real = std::env::var("HOME").unwrap();
        let scratch = std::env::temp_dir().join(format!("cove-secrets-test-{}", now()));
        std::fs::create_dir_all(scratch.join(".config/ndexr")).unwrap();
        // The AWS CLI keeps finding the machine's profile; Cove's files are the scratch ones.
        unsafe {
            std::env::set_var("AWS_CONFIG_FILE", format!("{real}/.aws/config"));
            std::env::set_var("AWS_SHARED_CREDENTIALS_FILE", format!("{real}/.aws/credentials"));
            std::env::set_var("HOME", &scratch);
        }
        let want = AwsSetup { login: AwsLogin::Profile { name: "default".into() }, prefix: format!("cove-test-{}/", now()), ..Default::default() };
        std::fs::write(setup_file(), serde_json::to_vec(&want).unwrap()).unwrap();
        let fake = "sk-test-cove-not-a-real-key-0000000000001";
        std::fs::write(scratch.join(".config/ndexr/openai-key"), format!("{fake}\n")).unwrap();
        let s = setup();
        let name = secret_name(&s, "openai");
        let cleanup = |s: &AwsSetup| {
            let k = keys(s).unwrap();
            let _ = aws(s, &["secretsmanager", "delete-secret", "--secret-id", &name, "--force-delete-without-recovery"], Some(&k), AWS_WAIT);
        };
        let result = std::panic::catch_unwind(|| {
            println!("{}", move_in("openai").unwrap());
            assert!(!scratch.join(".config/ndexr/openai-key").exists(), "the file goes once the key reads back");
            let v = view(String::new());
            let row = v.secrets.iter().find(|r| r.kind == "openai").unwrap();
            assert!(v.signed_in && row.stored && !row.on_disk, "{row:?}");
            assert_eq!(row.masked, masked(fake));
            assert!(!serde_json::to_string(&v).unwrap().contains(fake));
            assert_eq!(env_for(false).iter().find(|(k, _)| k == "OPENAI_API_KEY").map(|(_, v)| v.as_str()), Some(fake));
            println!("{}", remove("openai").unwrap());
            assert_eq!(get(&s, "openai", true).unwrap(), None, "removed reads as not kept");
            // Kept again within the seven days: restored, then written.
            put(&s, "openai", &value_for("openai", fake).unwrap()).unwrap();
            assert_eq!(get(&s, "openai", true).unwrap(), Some(value_for("openai", fake).unwrap()));
        });
        cleanup(&s);
        unsafe { std::env::set_var("HOME", &real) };
        let _ = std::fs::remove_dir_all(&scratch);
        result.unwrap();
        println!("{name}: moved in, read back, removed, restored, force-deleted");
    }

    #[test]
    fn a_private_file_is_0600_and_gone_when_dropped() {
        let p = Private::new("{\"x\":1}").unwrap();
        let path = p.0.clone();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert!(p.url().starts_with("file://"));
        drop(p);
        assert!(!path.exists());
    }
}
