//! Porkbun, the registrar for the endings Route 53 does not sell (operator,
//! 2026-12-12: "Add Porkbun"; .science is one). Its API v3, measured
//! 2026-12-12 against api.porkbun.com:
//! - `pricing/get` is public: `pricing.<tld>.registration` / `.renewal`,
//!   dollars as strings;
//! - `domain/checkDomain/<name>` needs the keys: `response.avail` "yes"/"no",
//!   `response.price` (what it costs now), `additional.renewal.price`,
//!   `premium` "yes"/"no";
//! - `domain/create/<name>` buys it from the account's prepaid credit:
//!   `cost` in cents, exactly the check's price, and `agreeToTerms`; an
//!   Idempotency-Key makes a retried approval the same purchase;
//! - `domain/updateNs/<name>` points it at the Route 53 zone the provisioner
//!   makes, so DNS and HTTPS follow as for every other site.
//! The keys are the platform's, beside its AWS ones in its .env:
//! PORKBUN_API_KEY and PORKBUN_SECRET_API_KEY.

use std::time::Duration;

use serde_json::{json, Value};

pub const NAME: &str = "Porkbun";
const API: &str = "https://api.porkbun.com/api/json/v3";

fn keys() -> Option<(String, String)> {
    Some((super::platform_env("PORKBUN_API_KEY")?, super::platform_env("PORKBUN_SECRET_API_KEY")?))
}

/// One call: its JSON when Porkbun says SUCCESS, else its own message.
fn call(path: &str, body: Value, signed: bool, once: Option<&str>) -> Result<Value, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(30))).http_status_as_error(false).build().into();
    let mut req = agent.post(&format!("{API}/{path}")).header("Content-Type", "application/json");
    if signed {
        let (k, s) = keys().ok_or("ndexr has no Porkbun account set up yet (PORKBUN_API_KEY in the platform's .env)")?;
        req = req.header("X-API-Key", &k).header("X-Secret-API-Key", &s);
    }
    if let Some(id) = once {
        req = req.header("Idempotency-Key", id);
    }
    let mut r = req.send(body.to_string()).map_err(|e| format!("{NAME}: {e}"))?;
    let text = r.body_mut().with_config().limit(1 << 22).read_to_string().map_err(|e| format!("{NAME}: {e}"))?;
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("{NAME}: {e}"))?;
    if v["status"].as_str() == Some("SUCCESS") {
        Ok(v)
    } else {
        // The code too: callers tell INVALID_TLD from a real failure by it.
        Err(format!("{NAME}: {} ({})", v["message"].as_str().unwrap_or("refused"), v["code"].as_str().unwrap_or("")))
    }
}

fn dollars(v: &Value) -> Option<f64> {
    v.as_str().and_then(|s| s.parse().ok()).or_else(|| v.as_f64())
}

/// The first year's and each renewal's list price for an ending; None when
/// Porkbun does not sell it either.
pub fn price(tld: &str) -> Result<Option<(f64, f64)>, String> {
    match call("pricing/get", json!({ "tlds": [tld] }), false, None) {
        Ok(v) => Ok(read_price(&v, tld)),
        Err(e) if e.contains("INVALID_TLD") || e.contains("not supported") => Ok(None),
        Err(e) => Err(e),
    }
}

fn read_price(v: &Value, tld: &str) -> Option<(f64, f64)> {
    let p = &v["pricing"][tld];
    let first = dollars(&p["registration"])?;
    Some((first, dollars(&p["renewal"]).unwrap_or(first)))
}

/// Whether a name is free, and its price today: (free, first year, renewal).
/// A premium name is refused: the API does not buy those.
pub fn check(name: &str) -> Result<(bool, f64, f64), String> {
    read_check(&call(&format!("domain/checkDomain/{name}"), json!({}), true, None)?, name)
}

fn read_check(v: &Value, name: &str) -> Result<(bool, f64, f64), String> {
    let r = &v["response"];
    let price = dollars(&r["price"]).unwrap_or(0.0);
    if r["premium"].as_str() == Some("yes") {
        return Err(format!("{name} is a premium name at {NAME} (${price:.2}); those are not bought through ndexr"));
    }
    let renew = dollars(&r["additional"]["renewal"]["price"]).unwrap_or(price);
    Ok((r["avail"].as_str() == Some("yes"), price, renew))
}

/// Buys it at `price` dollars; `request` keys the purchase, so approving
/// the same request twice never buys twice.
pub fn buy(name: &str, price: f64, request: i64) -> Result<(), String> {
    let cents = (price * 100.0).round() as i64;
    call(&format!("domain/create/{name}"), json!({ "cost": cents, "agreeToTerms": "yes" }), true, Some(&format!("ndexr-request-{request}"))).map(|_| ())
}

/// Whether the name is in ndexr's Porkbun account: getNs answers only for
/// the account's own names. No keys, or any refusal, is "not held".
pub fn held(name: &str) -> bool {
    keys().is_some() && call(&format!("domain/getNs/{name}"), json!({}), true, None).is_ok()
}

/// Hands the name's DNS to these name servers (the Route 53 zone's).
pub fn point(name: &str, ns: &[String]) -> Result<(), String> {
    call(&format!("domain/updateNs/{name}"), json!({ "ns": ns }), true, None).map(|_| ())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn reads_porkbuns_answers() {
        // As pricing/get answered on 2026-12-12.
        let v = json!({"status":"SUCCESS","pricing":{"science":{"registration":"10.79","renewal":"10.79"},"org":{"registration":"7.98","renewal":"11.84"}}});
        assert_eq!(super::read_price(&v, "org"), Some((7.98, 11.84)));
        assert_eq!(super::read_price(&v, "xyz"), None);
        // checkDomain's documented shape.
        let c = json!({"response":{"avail":"yes","price":"9.73","premium":"no","additional":{"renewal":{"price":"12.00"}}}});
        assert_eq!(super::read_check(&c, "a.science"), Ok((true, 9.73, 12.0)));
        let p = json!({"response":{"avail":"yes","price":"900.00","premium":"yes"}});
        assert!(super::read_check(&p, "x.science").unwrap_err().contains("premium"));
    }

    #[test]
    #[ignore = "live: reads Porkbun's public price list"]
    fn prices_from_porkbun() {
        let p = super::price("science").expect("price").expect("sold");
        assert!(p.0 > 0.0, "{p:?}");
    }
}
