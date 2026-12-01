//! A throwaway `cove multiuser` front, to try sign-in and the access gates
//! by hand without the live server: the real `handle` - routes, levels,
//! sessions in auth.db, page passwords, the provider sign-in - on a loopback
//! port, with its own state folder, and none of what `run` also starts for a
//! machine's people (the session reaper's stops, the shares units, the
//! storage keeper, cgroups, adopting sessions). Nothing here needs root.
//!
//!   COVE_STATE_DIR=<empty folder> COVE_NAME=cove.<test domain> \
//!   HARNESS_LISTEN=127.0.0.1:<port> HARNESS_CONF=<multiuser.conf> \
//!   HARNESS_ROUTES=<file of `host owner port access` lines> \
//!   [HARNESS_PASSWORDS=<host>=<password>,...] \
//!   cargo test --bin cove server::multiuser::harness::harness -- --ignored --exact --nocapture
//!
//! It serves until killed. The routes file is read again on every routes
//! scan (30 s), as the scan would read the projects' app.env files.

use super::*;

fn routes_from(path: &str) -> Vec<crate::server::routes::Route> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let [host, owner, port, access] = f[..] else { return None };
            let access = crate::server::auth::access::Access::parse(access)?;
            Some(crate::server::routes::Route {
                host: host.into(),
                owner: owner.into(),
                project_dir: String::new(),
                port: port.parse().ok()?,
                public: access == crate::server::auth::access::Access::Public,
                access,
                via: String::new(),
            })
        })
        .collect()
}

#[test]
#[ignore = "serves until killed; run by hand (see the module's doc)"]
fn harness() {
    let get = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} is not set"));
    let conf = parse_conf(&std::fs::read_to_string(get("HARNESS_CONF")).unwrap()).unwrap();
    crate::server::auth::oidc::install(conf.oidc.clone());
    let web = std::env::temp_dir().join(format!("cove-harness-web-{}", std::process::id()));
    std::fs::create_dir_all(&web).unwrap();
    let ctx = Arc::new(Ctx {
        conf,
        web,
        exe: std::env::current_exe().unwrap(),
        sessions: Default::default(),
        failures: Default::default(),
        modules: Default::default(),
        audit: Default::default(),
        people: None,
    });
    // HARNESS_PASSWORDS=host=password,...: page passwords, set the way
    // Query::SitePassword sets them.
    for pair in std::env::var("HARNESS_PASSWORDS").unwrap_or_default().split(',').filter(|p| !p.is_empty()) {
        let (h, pw) = pair.split_once('=').unwrap();
        crate::server::auth::store::live().unwrap().set_password(h, pw, "harness", crate::server::auth::now()).unwrap();
    }
    let domain = crate::api::primary_domain(&cove_name());
    let routes = get("HARNESS_ROUTES");
    crate::server::routes::start(&crate::server::routes::db_path(), &domain, move || routes_from(&routes)).unwrap();
    let listen = get("HARNESS_LISTEN");
    let server = Server::http(&listen).unwrap();
    println!("harness: {listen}, {} under {domain}, state {}", cove_name(), crate::server::auth::db_path().display());
    // The table fills on the scan thread's first pass.
    std::thread::sleep(Duration::from_millis(300));
    for req in server.incoming_requests() {
        let ctx = ctx.clone();
        std::thread::spawn(move || handle(&ctx, req));
    }
}
