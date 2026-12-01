//! Sign-in through an OpenID Connect provider (auth.ndexr.io, Google, a
//! company's Okta or Entra ID, Keycloak ...), next to the machine's own
//! passwords. Configured in multiuser.conf:
//!
//!   oidc-issuer               https://accounts.example.com - exactly as the
//!                             provider's `iss` says it
//!   oidc-client-id            this box's client at the provider
//!   oidc-client-secret-file   the client secret, in a file only the server's
//!                             own user can read (mode 600)
//!   oidc-redirect-uri         optional; https://<COVE_NAME>/__cove/oidc/callback
//!   oidc-email-map            a file of `email account` lines: who signs in
//!                             as which account on this machine
//!   oidc-account-rule         `map` (default: only the map's emails) or
//!                             `local-part` (ann@example.org is account ann;
//!                             needs oidc-allowed-domains)
//!   oidc-allowed-domains      email domains that may sign in at all
//!
//! The flow is the authorization code with PKCE (S256), a `state` bound to
//! the browser by a cookie, and a `nonce` in the ID token. The ID token's
//! signature is checked against the provider's JWKS (RS256 or ES256 only;
//! `none` and shared-secret HS256 never), then iss, aud (and azp), exp, iat,
//! nonce and email_verified. The account the email maps to must pass the same
//! rules as a password sign-in (min-uid, a login shell, allow-groups).
//!
//! Plain http is allowed for the provider only on loopback, which is how
//! the tests run a provider of their own.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;

/// Clock difference tolerated between this box and the provider.
const SKEW: i64 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    Map,
    LocalPart,
}

#[derive(Clone, PartialEq)]
pub struct Config {
    pub issuer: String,
    pub client_id: String,
    client_secret: String,
    pub redirect_uri: String,
    /// Lower-case email → account.
    pub email_map: HashMap<String, String>,
    pub rule: Rule,
    pub allowed_domains: Vec<String>,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("issuer", &self.issuer)
            .field("client_id", &self.client_id)
            .field("client_secret", &"<redacted>")
            .field("redirect_uri", &self.redirect_uri)
            .field("email_map", &self.email_map.len())
            .field("rule", &self.rule)
            .field("allowed_domains", &self.allowed_domains)
            .finish()
    }
}

/// An http(s) URL a provider may use: https, or http on loopback when the
/// issuer itself is on loopback over http.
fn url_ok(u: &str, loopback_http: bool) -> bool {
    let host_of = |rest: &str| rest.split(['/', '?', '#']).next().unwrap_or("").rsplit_once(':').map_or(rest.split(['/', '?', '#']).next().unwrap_or(""), |(h, _)| h).to_owned();
    if let Some(rest) = u.strip_prefix("https://") {
        let h = host_of(rest);
        return !h.is_empty() && !rest.contains('@') && !u.contains('#');
    }
    if let Some(rest) = u.strip_prefix("http://") {
        let h = host_of(rest);
        return loopback_http && ["127.0.0.1", "localhost", "[::1]"].contains(&h.as_str()) && !rest.contains('@');
    }
    false
}

fn loopback_http(issuer: &str) -> bool {
    url_ok(issuer, true) && issuer.starts_with("http://")
}

/// A file only this server's user may change (and, for a secret, read).
fn owned_file(path: &str, secret: bool) -> Result<String, String> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(path).map_err(|e| format!("{path}: {e}"))?;
    let me = unsafe { libc::geteuid() };
    let mask = if secret { 0o077 } else { 0o022 };
    if meta.uid() != me || meta.mode() & mask != 0 {
        return Err(format!("{path}: must be owned by the server's user and {}", if secret { "readable by it alone (chmod 600)" } else { "not group- or world-writable" }));
    }
    std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))
}

impl Config {
    /// From multiuser.conf's `oidc-*` lines; None when there are none.
    /// `valid_user` is multiuser's rule for an account name.
    pub fn from_keys(keys: &[(String, String)], cove_name: Option<&str>, valid_user: fn(&str) -> bool) -> Result<Option<Config>, String> {
        if keys.is_empty() {
            return Ok(None);
        }
        let mut v: HashMap<&str, &str> = HashMap::new();
        for (k, val) in keys {
            match k.as_str() {
                "oidc-issuer" | "oidc-client-id" | "oidc-client-secret-file" | "oidc-redirect-uri" | "oidc-email-map" | "oidc-account-rule" | "oidc-allowed-domains" => {
                    v.insert(k.as_str(), val.as_str());
                }
                other => return Err(format!("unknown setting {other}")),
            }
        }
        let need = |k: &str| v.get(k).copied().filter(|s| !s.is_empty()).ok_or_else(|| format!("OpenID Connect sign-in needs {k}"));
        let issuer = need("oidc-issuer")?.to_owned();
        let lb = loopback_http(&issuer);
        if !url_ok(&issuer, true) || issuer.contains('?') || issuer.contains('#') {
            return Err(format!("oidc-issuer {issuer}: an https URL (http only on loopback)"));
        }
        let client_id = need("oidc-client-id")?.to_owned();
        let client_secret = owned_file(need("oidc-client-secret-file")?, true)?.trim().to_owned();
        if client_secret.is_empty() {
            return Err("oidc-client-secret-file is empty".into());
        }
        let redirect_uri = match v.get("oidc-redirect-uri").filter(|s| !s.is_empty()) {
            Some(u) => (*u).to_owned(),
            None => format!("https://{}/__cove/oidc/callback", cove_name.filter(|n| !n.is_empty()).ok_or("oidc-redirect-uri, or COVE_NAME to make it from")?),
        };
        if !url_ok(&redirect_uri, lb || redirect_uri.starts_with("http://127.0.0.1") || redirect_uri.starts_with("http://localhost")) || !redirect_uri.ends_with("/__cove/oidc/callback") {
            return Err(format!("oidc-redirect-uri {redirect_uri}: https://<this server>/__cove/oidc/callback"));
        }
        let rule = match v.get("oidc-account-rule").copied().unwrap_or("map") {
            "map" => Rule::Map,
            "local-part" => Rule::LocalPart,
            other => return Err(format!("oidc-account-rule = {other}: map or local-part")),
        };
        let allowed_domains: Vec<String> = v.get("oidc-allowed-domains").map(|s| s.split([',', ' ']).map(|d| d.trim().trim_start_matches('@').to_ascii_lowercase()).filter(|d| !d.is_empty()).collect()).unwrap_or_default();
        if rule == Rule::LocalPart && allowed_domains.is_empty() {
            return Err("oidc-account-rule = local-part needs oidc-allowed-domains: anyone's ann@ is not your ann".into());
        }
        let mut email_map = HashMap::new();
        if let Some(path) = v.get("oidc-email-map").filter(|s| !s.is_empty()) {
            for (n, line) in owned_file(path, false)?.lines().enumerate() {
                let line = line.split('#').next().unwrap_or("").trim();
                if line.is_empty() {
                    continue;
                }
                let mut it = line.split_whitespace();
                let (Some(email), Some(account), None) = (it.next(), it.next(), it.next()) else {
                    return Err(format!("{path} line {}: `email account`", n + 1));
                };
                if !email.contains('@') || !valid_user(account) || account == "root" {
                    return Err(format!("{path} line {}: {email} {account}: an email and a login name (never root)", n + 1));
                }
                email_map.insert(email.to_ascii_lowercase(), account.to_owned());
            }
        }
        if rule == Rule::Map && email_map.is_empty() {
            return Err("OpenID Connect sign-in needs oidc-email-map (or oidc-account-rule = local-part): no one could sign in".into());
        }
        Ok(Some(Config { issuer, client_id, client_secret, redirect_uri, email_map, rule, allowed_domains }))
    }

    /// The account a verified email signs in as.
    pub fn account_for(&self, email: &str, valid_user: fn(&str) -> bool) -> Result<String, String> {
        let email = email.trim().to_ascii_lowercase();
        let Some((local, domain)) = email.rsplit_once('@') else { return Err("the provider gave no email".into()) };
        if !self.allowed_domains.is_empty() && !self.allowed_domains.iter().any(|d| d == domain) {
            return Err(format!("{domain} addresses do not sign in here"));
        }
        if let Some(a) = self.email_map.get(&email) {
            return Ok(a.clone());
        }
        match self.rule {
            Rule::LocalPart if valid_user(local) && local != "root" => Ok(local.to_owned()),
            _ => Err(format!("{email} has no account on this machine")),
        }
    }

    /// The provider's name for the sign-in page: its host.
    pub fn label(&self) -> String {
        self.issuer.split("://").nth(1).unwrap_or("").split(['/', ':']).next().unwrap_or("").to_owned()
    }
}

// ── the provider's published documents ──────────────────────────────────────

#[derive(Clone, Debug)]
struct Provider {
    authorization: String,
    token: String,
    jwks: String,
    /// client_secret_basic (the default) or client_secret_post.
    basic: bool,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(10))).max_redirects(0).http_status_as_error(false).build().into()
}

fn read_json(mut r: ureq::http::Response<ureq::Body>, what: &str) -> Result<Value, String> {
    let status = r.status().as_u16();
    let body = r.body_mut().with_config().limit(1 << 20).read_to_string().map_err(|e| format!("{what}: {e}"))?;
    if status != 200 {
        return Err(format!("{what}: HTTP {status}"));
    }
    serde_json::from_str(&body).map_err(|e| format!("{what}: {e}"))
}

fn get_json(url: &str, what: &str) -> Result<Value, String> {
    read_json(agent().get(url).header("Accept", "application/json").call().map_err(|e| format!("{what}: {e}"))?, what)
}

static PROVIDER: Mutex<Option<(String, Instant, Provider)>> = Mutex::new(None);
static JWKS: Mutex<Option<(String, Instant, Vec<Value>)>> = Mutex::new(None);

/// The discovery document, kept an hour. Its `issuer` must be ours exactly.
fn provider(cfg: &Config) -> Result<Provider, String> {
    if let Some((iss, at, p)) = PROVIDER.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        if *iss == cfg.issuer && at.elapsed() < Duration::from_secs(3600) {
            return Ok(p.clone());
        }
    }
    let d = get_json(&format!("{}/.well-known/openid-configuration", cfg.issuer.trim_end_matches('/')), "the provider's discovery document")?;
    let s = |k: &str| d.get(k).and_then(Value::as_str).unwrap_or("").to_owned();
    if s("issuer") != cfg.issuer {
        return Err(format!("the provider calls itself {:?}, not {:?}", s("issuer"), cfg.issuer));
    }
    let lb = loopback_http(&cfg.issuer);
    let p = Provider {
        authorization: s("authorization_endpoint"),
        token: s("token_endpoint"),
        jwks: s("jwks_uri"),
        basic: d.get("token_endpoint_auth_methods_supported").and_then(Value::as_array).is_none_or(|m| m.iter().any(|x| x == "client_secret_basic")),
    };
    for (k, u) in [("authorization_endpoint", &p.authorization), ("token_endpoint", &p.token), ("jwks_uri", &p.jwks)] {
        if !url_ok(u, lb) {
            return Err(format!("the provider's {k} {u:?} is not an https URL"));
        }
    }
    *PROVIDER.lock().unwrap_or_else(|e| e.into_inner()) = Some((cfg.issuer.clone(), Instant::now(), p.clone()));
    Ok(p)
}

/// The provider's keys, kept an hour; fetched again (at most once a minute)
/// when a token names a key we do not have - providers rotate them.
fn keys(cfg: &Config, p: &Provider, kid: Option<&str>) -> Result<Vec<Value>, String> {
    {
        let g = JWKS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((uri, at, ks)) = g.as_ref() {
            let fresh = *uri == p.jwks && at.elapsed() < Duration::from_secs(3600);
            let has = kid.is_none_or(|k| ks.iter().any(|j| j.get("kid").and_then(Value::as_str) == Some(k)));
            if fresh && (has || at.elapsed() < Duration::from_secs(60)) {
                return Ok(ks.clone());
            }
        }
    }
    let _ = cfg;
    let d = get_json(&p.jwks, "the provider's keys")?;
    let ks = d.get("keys").and_then(Value::as_array).cloned().unwrap_or_default();
    *JWKS.lock().unwrap_or_else(|e| e.into_inner()) = Some((p.jwks.clone(), Instant::now(), ks.clone()));
    Ok(ks)
}

// ── the ID token ────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub struct Claims {
    pub sub: String,
    pub email: String,
}

/// The ID token checked: signed by one of `keys`, by and for us, in date,
/// for this sign-in, with a verified email.
pub fn verify_id_token(jwt: &str, keys: &[Value], issuer: &str, client_id: &str, nonce: &str, now: i64) -> Result<Claims, String> {
    use super::b64url_decode;
    let parts: Vec<&str> = jwt.split('.').collect();
    let [h64, p64, s64] = parts[..] else { return Err("the ID token is not a signed JWT".into()) };
    let header: Value = b64url_decode(h64).and_then(|b| serde_json::from_slice(&b).ok()).ok_or("the ID token's header does not read")?;
    let payload: Value = b64url_decode(p64).and_then(|b| serde_json::from_slice(&b).ok()).ok_or("the ID token's claims do not read")?;
    let sig = b64url_decode(s64).ok_or("the ID token's signature does not read")?;
    let alg = header.get("alg").and_then(Value::as_str).unwrap_or("");
    if header.get("crit").is_some() {
        return Err("the ID token asks for extensions this server does not know".into());
    }
    let kty = match alg {
        "RS256" => "RSA",
        "ES256" => "EC",
        other => return Err(format!("ID tokens signed with {other:?} are not accepted (RS256 or ES256)")),
    };
    let kid = header.get("kid").and_then(Value::as_str);
    let fits = |k: &&Value| {
        let g = |n: &str| k.get(n).and_then(Value::as_str);
        g("kty") == Some(kty) && g("alg").is_none_or(|a| a == alg) && g("use").is_none_or(|u| u == "sig") && kid.is_none_or(|want| g("kid") == Some(want))
    };
    let candidates: Vec<&Value> = keys.iter().filter(fits).collect();
    let key = match (kid, candidates.as_slice()) {
        (_, [k]) => *k,
        (None, []) | (Some(_), []) => return Err("no key of the provider's signed this ID token".into()),
        (None, _) => return Err("the ID token names no key and the provider has several".into()),
        (Some(_), _) => return Err("the provider lists that key twice".into()),
    };
    let field = |n: &str| key.get(n).and_then(Value::as_str).and_then(b64url_decode).ok_or_else(|| format!("the provider's key has no usable {n}"));
    let msg = format!("{h64}.{p64}");
    let good = match alg {
        "RS256" => ring::signature::RsaPublicKeyComponents { n: field("n")?, e: field("e")? }.verify(&ring::signature::RSA_PKCS1_2048_8192_SHA256, msg.as_bytes(), &sig).is_ok(),
        _ => {
            if key.get("crv").and_then(Value::as_str) != Some("P-256") {
                return Err("an ES256 key must be on P-256".into());
            }
            let (x, y) = (field("x")?, field("y")?);
            if x.len() != 32 || y.len() != 32 {
                return Err("the provider's P-256 key is the wrong size".into());
            }
            let point = [&[4u8][..], &x, &y].concat();
            ring::signature::UnparsedPublicKey::new(&ring::signature::ECDSA_P256_SHA256_FIXED, point).verify(msg.as_bytes(), &sig).is_ok()
        }
    };
    if !good {
        return Err("the ID token's signature is not the provider's".into());
    }
    // Only now, signed, are the claims worth reading.
    let s = |n: &str| payload.get(n).and_then(Value::as_str);
    let num = |n: &str| payload.get(n).and_then(Value::as_i64);
    if s("iss") != Some(issuer) {
        return Err(format!("the ID token is from {:?}, not {issuer}", s("iss").unwrap_or("")));
    }
    let auds: Vec<&str> = match payload.get("aud") {
        Some(Value::String(a)) => vec![a.as_str()],
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    if !auds.contains(&client_id) {
        return Err("the ID token is for another client".into());
    }
    if (auds.len() > 1 || payload.get("azp").is_some()) && s("azp") != Some(client_id) {
        return Err("the ID token was issued to another client (azp)".into());
    }
    match num("exp") {
        Some(exp) if exp + SKEW > now => {}
        Some(_) => return Err("the ID token has expired".into()),
        None => return Err("the ID token has no expiry".into()),
    }
    if num("iat").is_some_and(|iat| iat > now + SKEW) || num("nbf").is_some_and(|nbf| nbf > now + SKEW) {
        return Err("the ID token is from the future".into());
    }
    if !s("nonce").is_some_and(|n| super::same(n, nonce)) {
        return Err("the ID token is not for this sign-in (nonce)".into());
    }
    if payload.get("email_verified") != Some(&Value::Bool(true)) {
        return Err("the provider has not verified this email".into());
    }
    let email = s("email").map(str::trim).filter(|e| e.contains('@')).ok_or("the provider gave no email")?.to_ascii_lowercase();
    Ok(Claims { sub: s("sub").unwrap_or("").to_owned(), email })
}

// ── the flow ────────────────────────────────────────────────────────────────

/// A query value, percent-encoded.
pub fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Off to the provider: where to send the browser, and the state its cookie
/// must carry back.
pub fn start(cfg: &Config, store: &super::store::Store, next: &str, now: i64) -> Result<(String, String), String> {
    let p = provider(cfg)?;
    let (state, nonce, verifier) = (super::random_hex(32), super::random_hex(32), super::random_hex(32));
    let challenge = super::b64url(ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes()).as_ref());
    store.put_pending(&state, &super::store::Pending { nonce: nonce.clone(), verifier, next: next.to_owned() }, now).map_err(|e| e.to_string())?;
    let sep = if p.authorization.contains('?') { '&' } else { '?' };
    let url = format!(
        "{}{sep}response_type=code&client_id={}&redirect_uri={}&scope=openid%20email&state={state}&nonce={nonce}&code_challenge={challenge}&code_challenge_method=S256",
        p.authorization,
        enc(&cfg.client_id),
        enc(&cfg.redirect_uri)
    );
    Ok((url, state))
}

fn b64std(b: &[u8]) -> String {
    let mut s = super::b64url(b).replace('-', "+").replace('_', "/");
    while s.len() % 4 != 0 {
        s.push('=');
    }
    s
}

/// Back from the provider: the code traded for an ID token, checked. Gives
/// the verified email and where the person was going.
pub fn finish(cfg: &Config, store: &super::store::Store, state: &str, cookie_state: Option<&str>, code: &str, now: i64) -> Result<(Claims, String), String> {
    // The state must be the one this browser was given (login CSRF: a link to
    // someone else's code would otherwise sign the visitor in as them).
    if state.is_empty() || !cookie_state.is_some_and(|c| super::same(c, state)) {
        return Err("this sign-in was not started in this browser - start again".into());
    }
    let pending = store.take_pending(state, now).ok_or("this sign-in has expired or was already used - start again")?;
    if code.is_empty() || code.len() > 4096 {
        return Err("the provider sent no code".into());
    }
    let p = provider(cfg)?;
    let mut form: Vec<(&str, &str)> = vec![("grant_type", "authorization_code"), ("code", code), ("redirect_uri", &cfg.redirect_uri), ("code_verifier", &pending.verifier), ("client_id", &cfg.client_id)];
    let mut req = agent().post(&p.token).header("Accept", "application/json");
    if p.basic {
        req = req.header("Authorization", &format!("Basic {}", b64std(format!("{}:{}", enc(&cfg.client_id), enc(&cfg.client_secret)).as_bytes())));
    } else {
        form.push(("client_secret", &cfg.client_secret));
    }
    let tok = read_json(req.send_form(form).map_err(|e| format!("the provider's token endpoint: {e}"))?, "the provider's token endpoint")?;
    let jwt = tok.get("id_token").and_then(Value::as_str).ok_or("the provider sent no ID token")?;
    let kid = jwt.split('.').next().and_then(super::b64url_decode).and_then(|b| serde_json::from_slice::<Value>(&b).ok()).and_then(|h| h.get("kid").and_then(Value::as_str).map(str::to_owned));
    let ks = keys(cfg, &p, kid.as_deref())?;
    let claims = verify_id_token(jwt, &ks, &cfg.issuer, &cfg.client_id, &pending.nonce, now)?;
    Ok((claims, pending.next))
}

static LIVE: std::sync::OnceLock<Option<Config>> = std::sync::OnceLock::new();

/// The server's provider, set once at start from its Conf.
pub fn install(c: Option<Config>) {
    let _ = LIVE.set(c);
}

pub fn live() -> Option<&'static Config> {
    LIVE.get().and_then(Option::as_ref)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::server::auth::b64url;
    use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};

    pub(crate) struct TestKey {
        pair: EcdsaKeyPair,
        pub kid: String,
    }

    impl TestKey {
        pub(crate) fn new(kid: &str) -> TestKey {
            let rng = ring::rand::SystemRandom::new();
            let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
            TestKey { pair: EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng).unwrap(), kid: kid.into() }
        }
        pub(crate) fn jwk(&self) -> Value {
            let p = self.pair.public_key().as_ref();
            serde_json::json!({"kty": "EC", "crv": "P-256", "alg": "ES256", "use": "sig", "kid": self.kid, "x": b64url(&p[1..33]), "y": b64url(&p[33..65])})
        }
        pub(crate) fn sign(&self, header: &Value, claims: &Value) -> String {
            let msg = format!("{}.{}", b64url(header.to_string().as_bytes()), b64url(claims.to_string().as_bytes()));
            let sig = self.pair.sign(&ring::rand::SystemRandom::new(), msg.as_bytes()).unwrap();
            format!("{msg}.{}", b64url(sig.as_ref()))
        }
        pub(crate) fn token(&self, claims: &Value) -> String {
            self.sign(&serde_json::json!({"alg": "ES256", "kid": self.kid, "typ": "JWT"}), claims)
        }
    }

    const ISS: &str = "https://id.example.org";
    const AUD: &str = "cove-box";
    const NOW: i64 = 1_800_000_000;

    fn claims() -> Value {
        serde_json::json!({"iss": ISS, "aud": AUD, "sub": "u1", "email": "Ann@Example.org", "email_verified": true, "nonce": "n0nce", "iat": NOW - 5, "exp": NOW + 300})
    }

    fn with(k: &str, v: Value) -> Value {
        let mut c = claims();
        c[k] = v;
        c
    }

    #[test]
    fn a_good_token_passes() {
        let key = TestKey::new("k1");
        let c = verify_id_token(&key.token(&claims()), &[key.jwk()], ISS, AUD, "n0nce", NOW).unwrap();
        assert_eq!(c, Claims { sub: "u1".into(), email: "ann@example.org".into() });
        // aud as a list, with azp naming us.
        let t = key.token(&with("aud", serde_json::json!([AUD, "other"])).as_object().cloned().map(|mut m| {
            m.insert("azp".into(), AUD.into());
            Value::Object(m)
        }).unwrap());
        assert!(verify_id_token(&t, &[key.jwk()], ISS, AUD, "n0nce", NOW).is_ok());
    }

    #[test]
    fn bad_tokens_fail() {
        let key = TestKey::new("k1");
        let other = TestKey::new("k1");
        let ks = [key.jwk()];
        let check = |t: &str| verify_id_token(t, &ks, ISS, AUD, "n0nce", NOW);
        let cases: Vec<(&str, String)> = vec![
            ("signed by another key", other.token(&claims())),
            ("wrong aud", key.token(&with("aud", "someone-else".into()))),
            ("aud list without us", key.token(&with("aud", serde_json::json!(["a", "b"])))),
            ("azp another client", key.token(&with("azp", "someone-else".into()))),
            ("expired", key.token(&with("exp", (NOW - SKEW - 1).into()))),
            ("no exp", key.token(&claims().as_object().cloned().map(|mut m| { m.remove("exp"); Value::Object(m) }).unwrap())),
            ("issued in the future", key.token(&with("iat", (NOW + 3600).into()))),
            ("wrong nonce", key.token(&with("nonce", "other".into()))),
            ("no nonce", key.token(&claims().as_object().cloned().map(|mut m| { m.remove("nonce"); Value::Object(m) }).unwrap())),
            ("email unverified", key.token(&with("email_verified", false.into()))),
            ("email_verified as a string", key.token(&with("email_verified", "true".into()))),
            ("no email", key.token(&with("email", "".into()))),
            ("wrong issuer", key.token(&with("iss", "https://evil.example".into()))),
            ("alg none", format!("{}.{}.", b64url(br#"{"alg":"none"}"#), b64url(claims().to_string().as_bytes()))),
            ("alg HS256", key.sign(&serde_json::json!({"alg": "HS256", "kid": "k1"}), &claims())),
            ("unknown kid", key.sign(&serde_json::json!({"alg": "ES256", "kid": "k9"}), &claims())),
            ("crit header", key.sign(&serde_json::json!({"alg": "ES256", "kid": "k1", "crit": ["x"]}), &claims())),
            ("two parts", "a.b".to_owned()),
            ("garbage", "!!.!!.!!".to_owned()),
        ];
        for (why, t) in cases {
            assert!(check(&t).is_err(), "{why} should fail");
        }
        // A token whose claims were changed after signing.
        let good = key.token(&claims());
        let mut parts: Vec<String> = good.split('.').map(str::to_owned).collect();
        parts[1] = b64url(with("email", "boss@example.org".into()).to_string().as_bytes());
        assert!(check(&parts.join(".")).unwrap_err().contains("signature"));
        // An RSA key named like ours does not verify an ES256 token.
        let rsa = serde_json::json!({"kty": "RSA", "kid": "k1", "n": "AQAB", "e": "AQAB"});
        assert!(verify_id_token(&good, &[rsa], ISS, AUD, "n0nce", NOW).is_err());
    }

    fn cfg(rule: Rule, domains: &[&str]) -> Config {
        Config {
            issuer: ISS.into(),
            client_id: AUD.into(),
            client_secret: "s".into(),
            redirect_uri: "https://cove.example.org/__cove/oidc/callback".into(),
            email_map: [("ann@example.org".to_owned(), "ann".to_owned())].into_iter().collect(),
            rule,
            allowed_domains: domains.iter().map(|d| (*d).to_owned()).collect(),
        }
    }

    #[test]
    fn emails_to_accounts() {
        let v = crate::server::multiuser::valid_user;
        assert_eq!(cfg(Rule::Map, &[]).account_for("ANN@example.org", v).unwrap(), "ann");
        assert!(cfg(Rule::Map, &[]).account_for("bob@example.org", v).is_err());
        assert!(cfg(Rule::Map, &["lab.org"]).account_for("ann@example.org", v).is_err(), "domain not allowed, even when mapped");
        let lp = cfg(Rule::LocalPart, &["example.org"]);
        assert_eq!(lp.account_for("bob@example.org", v).unwrap(), "bob");
        assert!(lp.account_for("bob@evil.org", v).is_err());
        assert!(lp.account_for("root@example.org", v).is_err());
        assert!(lp.account_for("Bad Name@example.org", v).is_err());
        assert!(lp.account_for("a@b@example.org", v).is_err());
    }

    #[test]
    fn config_is_strict() {
        let dir = std::env::temp_dir().join(format!("cove-oidc-conf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let secret = dir.join("secret");
        std::fs::write(&secret, "s3cret\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o600)).unwrap();
        let map = dir.join("map");
        std::fs::write(&map, "# who\nann@example.org ann\n").unwrap();
        std::fs::set_permissions(&map, std::fs::Permissions::from_mode(0o644)).unwrap();
        let kv = |extra: &[(&str, &str)]| -> Vec<(String, String)> {
            let mut v = vec![("oidc-issuer", ISS), ("oidc-client-id", AUD), ("oidc-client-secret-file", secret.to_str().unwrap()), ("oidc-email-map", map.to_str().unwrap())];
            v.retain(|(k, _)| !extra.iter().any(|(e, _)| e == k));
            v.extend(extra.iter().copied().filter(|(_, x)| !x.is_empty()));
            v.into_iter().map(|(a, b)| (a.to_owned(), b.to_owned())).collect()
        };
        let v = crate::server::multiuser::valid_user;
        assert_eq!(Config::from_keys(&[], None, v).unwrap(), None);
        let c = Config::from_keys(&kv(&[]), Some("cove.example.org"), v).unwrap().unwrap();
        assert_eq!(c.redirect_uri, "https://cove.example.org/__cove/oidc/callback");
        assert!(!format!("{c:?}").contains("s3cret"), "Debug never shows the secret");
        assert!(Config::from_keys(&kv(&[]), None, v).is_err(), "no COVE_NAME, no redirect");
        assert!(Config::from_keys(&kv(&[("oidc-issuer", "http://id.example.org")]), Some("c.example.org"), v).is_err(), "plain http off loopback");
        assert!(Config::from_keys(&kv(&[("oidc-issuer", "http://127.0.0.1:9")]), Some("c.example.org"), v).is_ok(), "loopback for tests");
        assert!(Config::from_keys(&kv(&[("oidc-redirect-uri", "https://evil.com/cb")]), None, v).is_err());
        assert!(Config::from_keys(&kv(&[("oidc-scopes", "x")]), Some("c.example.org"), v).is_err(), "unknown key");
        assert!(Config::from_keys(&kv(&[("oidc-account-rule", "local-part")]), Some("c.example.org"), v).is_err(), "local-part without domains");
        assert!(Config::from_keys(&kv(&[("oidc-account-rule", "local-part"), ("oidc-allowed-domains", "example.org")]), Some("c.example.org"), v).is_ok());
        std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(Config::from_keys(&kv(&[]), Some("c.example.org"), v).is_err(), "a secret others can read");
        std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::set_permissions(&map, std::fs::Permissions::from_mode(0o666)).unwrap();
        assert!(Config::from_keys(&kv(&[]), Some("c.example.org"), v).is_err(), "a map anyone can change");
        std::fs::set_permissions(&map, std::fs::Permissions::from_mode(0o644)).unwrap();
        std::fs::write(&map, "ann@example.org root\n").unwrap();
        assert!(Config::from_keys(&kv(&[]), Some("c.example.org"), v).is_err(), "never root");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn url_rules() {
        assert!(url_ok("https://id.example.org/auth", false));
        assert!(!url_ok("http://id.example.org/auth", true));
        assert!(url_ok("http://127.0.0.1:8080/auth", true));
        assert!(!url_ok("http://127.0.0.1:8080/auth", false));
        assert!(!url_ok("https://user@id.example.org/", false));
        assert!(!url_ok("javascript:alert(1)", true));
        assert_eq!(enc("a b/c?d=é"), "a%20b%2Fc%3Fd%3D%C3%A9");
        assert_eq!(b64std(b"ab:c"), "YWI6Yw==");
    }
}
