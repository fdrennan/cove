//! A domain of a person's own - ndexr.org, a-lab.com - bought through ndexr
//! (operator, 2026-12-12: "if approved by admin, should be able to create top
//! level domains like ndexr.science ... orgs, coms, etc with price given
//! ahead"). The registrar is Amazon Route 53 on ndexr's AWS account, the one
//! the platform's provisioner already buys with (src/r/users/site_provision.r),
//! so the zone, DNS and HTTPS follow as they do for every site.
//!
//! - `quote`: the registrar's own price and whether the name is free, read
//!   live (ListPrices, CheckDomainAvailability) - never a table typed here.
//!   Route 53 does not sell every ending (.science is not among them): that
//!   is said as "unsold", not offered.
//! - `register`: an admin's yes to a request filed from Projects. The name is
//!   recorded as the sender's and provision_start buys it, makes its zone,
//!   DNS, certificate and route; the request is answered and closed.
//! What a person pays for it is billing.ndexr.io's to decide (referred); the
//! admin approves with the registrar's price in front of them.
//!
//! An ending Route 53 does not sell goes to Porkbun (registrar/porkbun.rs,
//! operator 2026-12-12): bought there, then pointed at the Route 53 zone the
//! provisioner makes, so the rest is the same. An ending both sell stays
//! with Route 53 even where Porkbun is cheaper (.com $11.81 there, about $15
//! here): operator, 2026-12-12, "Keep Route 53 first". Do not pick by price.

pub(crate) mod porkbun;

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::api::{registrable, DomainQuote, REGISTER_TRYING};

const REGISTRAR: &str = "Amazon Route 53";

/// Prices by ending for a day; whether a name is free for five minutes.
static PRICES: Mutex<Option<HashMap<String, (Instant, Option<(f64, f64)>)>>> = Mutex::new(None);
static FREE: Mutex<Option<HashMap<String, (Instant, String)>>> = Mutex::new(None);

/// A variable from the platform's .env (AWS_ACCESS, AWS_SECRET).
pub(super) fn platform_env(name: &str) -> Option<String> {
    let env = std::fs::read_to_string(crate::host::platform_root().join(".env")).ok()?;
    env.lines()
        .filter_map(|l| l.trim().strip_prefix("export ").unwrap_or(l.trim()).split_once('='))
        .filter(|(n, _)| n.trim() == name)
        .map(|(_, v)| v.trim().trim_matches(['"', '\'']).to_owned())
        .rfind(|v| !v.is_empty())
}

/// One Route 53 Domains call (us-east-1, where that API lives) on ndexr's
/// account: its JSON, or the registrar's error.
fn aws(args: &str) -> Result<serde_json::Value, String> {
    aws_on("route53domains", args)
}

/// Any AWS call on ndexr's account (route53domains, route53).
fn aws_on(service: &str, args: &str) -> Result<serde_json::Value, String> {
    let bin = crate::host::secrets::aws_bin().ok_or("the aws program is not installed here")?;
    let (id, secret) = match (platform_env("AWS_ACCESS"), platform_env("AWS_SECRET")) {
        (Some(i), Some(s)) => (i, s),
        _ => return Err("registering a domain goes through cove.ndexr.io".into()),
    };
    let out = std::process::Command::new(bin)
        .args([service, "--region", "us-east-1", "--output", "json"])
        .args(args.split(' '))
        .env("AWS_ACCESS_KEY_ID", id)
        .env("AWS_SECRET_ACCESS_KEY", secret)
        .env_remove("AWS_SESSION_TOKEN")
        .env_remove("AWS_PROFILE")
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())
}

/// The first year's and each renewal's price for an ending; None when the
/// registrar does not sell it.
fn price(tld: &str) -> Result<Option<(f64, f64)>, String> {
    if let Some((at, p)) = PRICES.lock().unwrap().get_or_insert_with(HashMap::new).get(tld) {
        if at.elapsed() < Duration::from_secs(86_400) {
            return Ok(*p);
        }
    }
    let p = match aws(&format!("list-prices --tld {tld}")) {
        Ok(v) => {
            let first = &v["Prices"][0];
            let usd = |k: &str| first[k]["Price"].as_f64();
            usd("RegistrationPrice").map(|r| (r, usd("RenewalPrice").unwrap_or(r)))
        }
        Err(e) if e.contains("UnsupportedTLD") => None,
        Err(e) => return Err(e),
    };
    PRICES.lock().unwrap().get_or_insert_with(HashMap::new).insert(tld.to_owned(), (Instant::now(), p));
    Ok(p)
}

/// AVAILABLE, UNAVAILABLE, RESERVED ... as the registrar says it.
fn availability(name: &str) -> Result<String, String> {
    if let Some((at, a)) = FREE.lock().unwrap().get_or_insert_with(HashMap::new).get(name) {
        if at.elapsed() < Duration::from_secs(300) {
            return Ok(a.clone());
        }
    }
    let a = aws(&format!("check-domain-availability --domain-name {name}"))?["Availability"].as_str().unwrap_or("").to_owned();
    FREE.lock().unwrap().get_or_insert_with(HashMap::new).insert(name.to_owned(), (Instant::now(), a.clone()));
    Ok(a)
}

/// Whether the name is registered in one of ndexr's own registrar accounts
/// (operator, 2026-12-12, on rxedn.com: "I own it I should be able to see it
/// or create it"): Route 53 Domains answers get-domain-detail only for its
/// account's names, Porkbun getNs only for its. Such a name is "ours" - set
/// up, never bought - where the registrar alone says only "taken".
fn ours(name: &str) -> bool {
    static SEEN: Mutex<Option<HashMap<String, (Instant, bool)>>> = Mutex::new(None);
    if let Some((at, a)) = SEEN.lock().unwrap().get_or_insert_with(HashMap::new).get(name) {
        if at.elapsed() < Duration::from_secs(300) {
            return *a;
        }
    }
    let a = aws(&format!("get-domain-detail --domain-name {name}")).is_ok() || porkbun::held(name);
    SEEN.lock().unwrap().get_or_insert_with(HashMap::new).insert(name.to_owned(), (Instant::now(), a));
    a
}

/// Porkbun's answer for a name, kept five minutes like Route 53's.
fn porkbun_check(name: &str) -> Result<(bool, f64, f64), String> {
    static SEEN: Mutex<Option<HashMap<String, (Instant, (bool, f64, f64))>>> = Mutex::new(None);
    if let Some((at, a)) = SEEN.lock().unwrap().get_or_insert_with(HashMap::new).get(name) {
        if at.elapsed() < Duration::from_secs(300) {
            return Ok(*a);
        }
    }
    let a = porkbun::check(name)?;
    SEEN.lock().unwrap().get_or_insert_with(HashMap::new).insert(name.to_owned(), (Instant::now(), a));
    Ok(a)
}

pub fn quote(name: &str) -> Result<DomainQuote, String> {
    let n = name.trim().trim_end_matches('.').to_ascii_lowercase();
    if !registrable(&n) {
        return Err(format!("{n}: a name to buy is one word and its ending, like ndexr.org"));
    }
    let tld = n.rsplit('.').next().unwrap_or_default();
    let mut q = DomainQuote { name: n.clone(), registrar: REGISTRAR.into(), ..Default::default() };
    match price(tld)? {
        // Not Route 53's: Porkbun's, when it sells the ending.
        None => match porkbun::price(tld)? {
            None => q.state = "unsold".into(),
            Some(_) => {
                q.registrar = porkbun::NAME.into();
                let (free, p, r) = porkbun_check(&n)?;
                (q.price, q.renew) = (p, r);
                q.state = if free { "available" } else { "taken" }.into();
            }
        },
        Some((p, r)) => {
            (q.price, q.renew) = (p, r);
            q.state = match availability(&n)?.as_str() {
                "AVAILABLE" => "available",
                "" | "DONT_KNOW" | "PENDING" => "unknown",
                _ => "taken",
            }
            .into();
        }
    }
    if q.state == "taken" && ours(&n) {
        q.state = "ours".into();
    }
    Ok(q)
}

/// Buys the name: recorded as `sender`'s, then the platform's provisioner
/// (registration, zone, DNS, certificate, route), as the platform account.
const REGISTER_R: &str = r#"
args <- commandArgs(TRUE); owner <- args[[length(args)]]; h <- tolower(args[[1]])
out <- function(x) { cat(jsonlite::toJSON(x, auto_unbox = TRUE, null = "null")); quit(status = 0) }
options(box.path = Sys.getenv("NDEXR_SRC"))
box::use(ud = r/users/user_domains, reg = r/domains/registry, pg = r/connections/postgres, sp = r/users/site_provision)
if (!grepl("^[a-z0-9]([a-z0-9-]*[a-z0-9])?\\.[a-z]{2,}$", h)) out(list(error = paste0(h, ": not a name to buy")))
email <- tryCatch({
  con <- pg$connection_postgres_direct(); on.exit(pool::poolReturn(con), add = TRUE)
  r <- DBI::dbGetQuery(con, "SELECT email FROM ndexr_users WHERE lower(username) = lower($1) LIMIT 1", params = list(owner))
  if (nrow(r)) r$email[[1]] else ""
}, error = function(e) out(list(error = paste0("the database did not answer (", conditionMessage(e), ") - try again in a minute"))))
if (!nzchar(email)) out(list(error = paste0("no ndexr account named ", owner)))
other <- tryCatch(reg$domain_owner(h), error = function(e) "")
if (length(other) && nzchar(other[[1]]) && tolower(other[[1]]) != tolower(email)) out(list(error = paste0(h, " belongs to someone else")))
r <- tryCatch(ud$user_domains_add(email, h), error = function(e) e)
if (inherits(r, "error")) out(list(error = conditionMessage(r)))
res <- tryCatch(sp$provision_start(h, email, access = "owner", category = "Cove"), error = function(e) e)
if (inherits(res, "error")) out(list(error = conditionMessage(res)))
out(list(host = h, run = if (is.list(res) && !is.null(res$id)) as.character(res$id) else ""))
"#;

/// An admin's Approve on request `id` (`Query::DomainRegister`).
pub fn register(admin: &str, id: i64) -> Result<String, String> {
    let r = crate::host::messages::request_for_approval(admin, id)?;
    if !r["admin"].as_bool().unwrap_or(false) {
        return Err("only an admin approves buying a domain".into());
    }
    let (name, sender) = (r["domain"].as_str().unwrap_or_default().to_owned(), r["sender"].as_str().unwrap_or_default().to_owned());
    if r["trying"].as_str() != Some(REGISTER_TRYING) {
        return Err(format!("request #{id} does not ask to register a domain"));
    }
    if matches!(r["status"].as_str(), Some("resolved" | "wontfix")) {
        return Err(format!("request #{id} is closed already"));
    }
    if sender.is_empty() {
        return Err(format!("request #{id} has no ndexr account behind it"));
    }
    // Asked again now: the name may have gone, or its price moved, since.
    FREE.lock().unwrap().get_or_insert_with(HashMap::new).remove(&name);
    let q = quote(&name)?;
    let held = q.state == "ours";
    if !held && q.state != "available" {
        let now = if q.state == "unsold" { format!("not sold by {REGISTRAR} or {}", porkbun::NAME) } else { q.state.clone() };
        return Err(format!("{name} is {now} - not bought"));
    }
    // Porkbun's is bought here, before the provisioner: it buys only from
    // Route 53, and finds this one bought and its zone to make.
    let at_porkbun = !held && q.registrar == porkbun::NAME;
    if at_porkbun {
        porkbun::buy(&name, q.price, id)?;
    }
    let v = crate::host::platform_r_as(&sender, "register.R", REGISTER_R, &[&name], 180)?;
    if let Some(e) = v["error"].as_str() {
        let also = if at_porkbun { format!(" ({name} is bought at {}; approve again to finish)", porkbun::NAME) } else { String::new() };
        return Err(format!("{e}{also}"));
    }
    if at_porkbun {
        point_when_zoned(name.clone());
    } else if !held {
        point_registration_at_site_zone(name.clone());
    }
    let words = if held {
        format!("Approved: {name} is ndexr's already, so nothing was bought. It is set up as your site: its DNS and HTTPS follow on their own, and it is in your projects as {name}.")
    } else {
        format!(
        "Approved: {name} is being registered for you at {} (${:.2} for the first year, ${:.2} a year after). Its DNS and HTTPS follow on their own, usually within the hour; it is in your projects as {name}.",
            q.registrar, q.price, q.renew
        )
    };
    crate::host::messages::act(admin, &crate::api::InboxAct::Post { id, body: words })?;
    crate::host::messages::act(admin, &crate::api::InboxAct::Status { id, status: "resolved".into() })?;
    Ok(name)
}

/// The Route 53 zone's name servers, once the provisioner has made it: the
/// zone holding the site's A record. Buying at Route 53 makes a second, empty
/// zone of its own ("HostedZone created by Route53 Registrar") and delegates
/// the name to that one, so the first zone by name can be the wrong one
/// (yarnvm.com, 2026-12-17: bought, A record in one zone, .com pointed at the
/// other, and the site never resolved).
fn zone_ns(name: &str) -> Result<Vec<String>, String> {
    let z = aws_on("route53", &format!("list-hosted-zones-by-name --dns-name {name} --max-items 5"))?;
    let want = format!("{name}.");
    let ids: Vec<String> = z["HostedZones"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|h| h["Name"].as_str() == Some(want.as_str()))
        .filter_map(|h| h["Id"].as_str().map(|i| i.trim_start_matches("/hostedzone/").to_owned()))
        .collect();
    let id = ids
        .into_iter()
        .find(|id| {
            aws_on("route53", &format!("list-resource-record-sets --hosted-zone-id {id}"))
                .map(|r| r["ResourceRecordSets"].as_array().into_iter().flatten().any(|x| x["Type"].as_str() == Some("A") && x["Name"].as_str() == Some(want.as_str())))
                .unwrap_or(false)
        })
        .ok_or(format!("no Route 53 zone with {name}'s address yet"))?;
    let g = aws_on("route53", &format!("get-hosted-zone --id {id}"))?;
    let ns: Vec<String> = g["DelegationSet"]["NameServers"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect();
    if ns.is_empty() {
        return Err(format!("{name}'s zone has no name servers"));
    }
    Ok(ns)
}

/// After a Porkbun purchase: every 30 s for half an hour, the provisioner's
/// zone is looked for and Porkbun pointed at it. The provisioner waits 20
/// minutes for a new zone to resolve before its certificate, which this
/// fits inside.
/// A name bought at Route 53: once the provisioner's zone holds its address,
/// the registration is delegated to that zone's name servers, not the empty
/// one buying made. Tries every 30 s for 30 minutes.
fn point_registration_at_site_zone(name: String) {
    std::thread::spawn(move || {
        let mut last = String::new();
        for _ in 0..60 {
            let step = zone_ns(&name).and_then(|ns| {
                let d = aws_on("route53domains", &format!("get-domain-detail --domain-name {name}"))?;
                let mut now: Vec<String> = d["Nameservers"].as_array().into_iter().flatten().filter_map(|n| n["Name"].as_str().map(|x| x.trim_end_matches('.').to_lowercase())).collect();
                let mut want: Vec<String> = ns.iter().map(|x| x.trim_end_matches('.').to_lowercase()).collect();
                now.sort();
                want.sort();
                if now == want {
                    return Ok(false);
                }
                let list: Vec<String> = ns.iter().map(|n| format!("Name={n}")).collect();
                aws_on("route53domains", &format!("update-domain-nameservers --domain-name {name} --nameservers {}", list.join(" ")))?;
                Ok(true)
            });
            match step {
                Ok(false) => {
                    eprintln!("registrar: {name} is delegated to its site's zone");
                    return;
                }
                Ok(true) => eprintln!("registrar: {name} pointed at its site's zone"),
                Err(e) => last = e,
            }
            std::thread::sleep(Duration::from_secs(30));
        }
        eprintln!("registrar: {name}: not delegated to its site's zone after 30 minutes: {last}");
    });
}

fn point_when_zoned(name: String) {
    std::thread::spawn(move || {
        let mut last = String::new();
        for _ in 0..60 {
            match zone_ns(&name).and_then(|ns| porkbun::point(&name, &ns).map(|_| ns)) {
                Ok(ns) => {
                    eprintln!("registrar: {name} at {} now uses {}", porkbun::NAME, ns.join(" "));
                    return;
                }
                Err(e) => last = e,
            }
            std::thread::sleep(Duration::from_secs(30));
        }
        eprintln!("registrar: {name}: name servers not set at {} after 30 minutes: {last}", porkbun::NAME);
    });
}

#[cfg(test)]
mod tests {
    /// Read-only against the registrar on the platform's account: asks
    /// prices and whether names are free, buys nothing.
    #[test]
    #[ignore = "live: reads Route 53 Domains with the platform's AWS keys"]
    fn quotes_from_the_registrar() {
        let q = super::quote("ndexr.org").expect("quote");
        assert!(q.price > 0.0 && q.renew > 0.0, "{q:?}");
        assert_eq!(super::quote("google.com").expect("quote").state, "taken");
        // In ndexr's own Route 53 account: set up, not bought.
        assert_eq!(super::quote("rxedn.com").expect("quote").state, "ours");
        // Not Route 53's ending: Porkbun answers for it.
        match super::quote("ndexr.science") {
            Ok(q) => assert_eq!(q.registrar, "Porkbun"),
            Err(e) => assert!(e.contains("Porkbun"), "without its keys, Porkbun is named: {e}"),
        }
        eprintln!("{q:?}");
    }

    #[test]
    fn only_a_word_and_its_ending_is_bought() {
        use crate::api::registrable;
        assert!(registrable("ndexr.org") && registrable("a-lab.science") && registrable("Ndexr.COM."));
        assert!(!registrable("ndexr.io"), "ndexr's own");
        assert!(!registrable("fire.ndexr.io") && !registrable("x.co.uk"), "names under another are made, not bought");
        assert!(!registrable("ndexr") && !registrable("-a.org") && !registrable("a.c") && !registrable("a.c0m"));
    }
}
