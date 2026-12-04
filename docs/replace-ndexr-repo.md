# Cove replaces the ndexr repo

Operator, 2026-12-01: much of what Cove has become is what the root ndexr repo
has tried to do for a long time; Cove is the back end that facilitates it. Move
the root repo's jobs (network, domain routing, how many versions of an app run
at once) into Cove or the `ndexr` CLI, one at a time, until a box runs Cove
instead of the repo with:

- **(a) nothing but CVMFS** (`/opt/ndexr/stack`): no repo checkout, no
  podman-compose platform, no apt nginx or certbot;
- **(b) one domain plus its wildcard**: the box answers `example.org` and
  `*.example.org` and serves every project under it.

Postgres goes too (same day): SQLite on the owning box's local disk, one file
per owner, streamed to S3 by Litestream; append-only logs and analytics to
Parquet on S3, read with DuckDB.

Rule for the whole move: we do not break userspace. Each step leaves the old
path serving until its last user has moved.

## Where each job lives now, and where it goes

Measured 2026-12-01 (two surveys of the root repo and of Cove + CLI).

| Job | Root repo today | Needs beyond CVMFS | Cove / CLI today | Goes to |
|---|---|---|---|---|
| Ingress | Edge 3.146.148.247 is TCP passthrough with PROXY protocol; `ndexr-router-tunnel.service` (autossh `-R` 8443/8080/2222) | ssh/autossh, root unit, router config, Route53 creds | Atlas reads it (`atlas/serving.rs`); nothing writes it | CLI: `ndexr edge` (tunnel unit + router stream entry), for boxes with no public IP |
| DNS | Route53 wildcard `*.ndexr.io`; `site_provision.r:540-670` UPSERTs deeper names and custom zones | aws CLI + `~/.aws` | `ndexr aws managed` writes `<name>` + `*.<name>` (zone hard-coded) | CLI: general `ndexr dns` (apex + wildcard for any zone) |
| TLS | One DNS-01 wildcard lineage + 191 HTTP-01 lineages; host `certbot.timer`; compose certbot exits 1 | apt certbot + route53 plugin, podman, root | Caddy (stack) on-demand TLS, `/__tls/ask` | Caddy from the stack; DNS-01 wildcard option so one cert covers `*.domain` |
| Front (vhosts) | Host nginx, repo bind-mounted as `/etc/nginx`, 410 vhosts: 201 → R router, 65 `port:`, 10 cell, 5 tenant | apt nginx, root, repo checkout | `cove setup-front` writes Caddyfile; `cove serve` routes `<project>.<domain>` by Host | Caddy → `cove multiuser` for every host under the domain |
| Domain routing | `src/app.r` `.route()` + `registry.r` over `domain_registry` (public 73, login 244, admin 37, owner 5), `domain_apps`, `domain_merges` | Postgres, R containers, repo | `host::project_port` (single-user only) | `cove multiuser` routes table (SQLite) — **step 1, in progress** |
| Access gates | nginx `auth_request` → ndexr-auth `/__check`, `/__admin_check`, `/__owner_check`, site passwords | ndexr-auth container, Postgres, `.env` | multiuser PAM or proxy (`X-Remote-User` + `X-Cove-Key`); `APP_PUBLIC` | Cove decides per route: public / signed-in / owner / password |
| Identity | ndexr-auth (Google, email code, `ndx_token` HMAC), tables `admin_users`, `ndexr_users`, `api_keys`, `site_passwords` | Postgres, Google OAuth file, secret | PAM or proxy; client of ndexr-auth; in-memory cookie store | Cove sign-in with PAM plus OIDC client; sessions persisted in SQLite |
| App processes | 5 R replicas (ip_hash 9000-9004), tenant pool, 65 port apps under 5 system units, 7 user units, 1 front unit and bare `up.sh` | podman-compose, image, repo, Postgres | `.cove/{build,up,down}.sh`, `free_app_port` 8830-8999, no supervisor | Cove supervises every project app (restart on crash and boot) |
| Versions side by side | None: one live tree, hot reload | — | Git versions with restore; one port per project | `<label>--<ver>.<domain>` per running version (up to 3), `<label>--dev` for the working copy, promote = health then one SQLite write then a 60 s drain, no 502 (#924) — **step 3, landed 2026-12-01** |
| Scheduler | `ndexr loop` + `platform-loop` `loop_tasks` (23 enabled) | Postgres, R | — | CLI loop with tasks in SQLite |
| Shiny `module.r` sites | The R router itself | R, repo | `APP_KIND=module` = "the platform serves it" | Each site becomes a port app (`shiny::runApp` on its own port, R from the stack) |
| Cells | rootless podman per account, cell-agent wake on 502 | root, podman, Postgres | multiuser per-user sessions | Later; not needed for (a)+(b) |

## Order

1. **Wildcard routing in `cove multiuser`** (in progress, 2026-12-01). A SQLite
   routes table at `/var/lib/cove/routes.db`, filled by scanning every
   account's projects (folder name = host, `.cove/app.env` = port and
   public); `manual` rows survive the scan for aliases and versions.
   Requests under the box's domain stream to the app, websockets included.
   `/__tls/ask` approves only Cove's own name and routed hosts.
2. **App supervisor** (built 2026-12-01, `app/src/server/supervisor.rs`).
   Cove starts every routed app at boot and restarts it on crash; replaces
   the 13 hand-made units and the bare `up.sh` processes. A thread in
   `cove multiuser`, on only where routes are (COVE_NAME set) and
   `supervise = true` (the default) in multiuser.conf. It reads the routes
   table (`kind = 'app'` rows with a port, the `<domain>@<owner>` Shiny
   hosts included; `module` rows have no process of their own) and keeps its
   own beside it in routes.db:
   `apps(project_dir, owner, desired up|down, restarts, window_started,
   last_start, last_ok, last_error, state)`. An app is supervised only once
   Cove has seen it wanted up (Up pressed, or its port seen answering); Down
   leaves it down. Every 20 s a `desired = 'up'` app that does not answer
   has its `.cove/up.sh` run as the route's owner (through run-as), at most
   5 starts in 10 minutes, then `failing` with the output's tail. It never
   starts over a held port, over a running up/down/build, within 30 s of a
   press, in the first 3 minutes after boot, or in a folder an enabled
   systemd unit runs (`state = 'unit'`). Read it with
   `Query::AppSupervision { host }`; the App pane does not show it yet.
   Units the supervisor makes redundant once routes are on (measured
   2026-12-01; retire each after its app shows `state = 'up'` under the
   supervisor with the unit stopped):
   - system: `cove-app-test.fdrennan.ndexr.io` (enabled, crash-looping in
     auto-restart), `cove-app-cool.ndexr.io`, `cove-app-ggsdfgg.ndexr.io`,
     `cove-app-jjjk.ndexr.io`, `cove-app-yhgfddgg.ndexr.io` (disabled,
     deploy-app.sh leftovers);
   - ubuntu's user units: `app-ops.ndexr.io`, `app-kalshi.ndexr.io`,
     `app-social.ndexr.io`, `app-box.biomarker.ndexr.io`, `commons-app`,
     `commons-data` (enabled), `app-biomarker360.ndexr.io`,
     `app-meet.ndexr.io`, `app-kids-videos.ndexr.io` (disabled);
   - front: `ndexr-io-front` (ndexr.io).
   `daw-media` runs from /home/ubuntu, not a project folder: not an app the
   routes know, so it stays a unit.
3. **Versions side by side** (landed 2026-12-01, `app/src/server/versions.rs`). The wildcard covers one label, so
   version `<ver>` (a commit's first 7 hex) of `<label>.<domain>` answers at
   `<label>--<ver>.<domain>`, and the working copy at `<label>--dev.<domain>`
   once anything is promoted; until then nothing changes. A version is the
   commit laid out by `git archive` (as the project's owner) under
   `/var/lib/cove/versions/<owner>/<label>/<ver>/`, its APP_PORT rewritten in
   its own app.env, built with build.sh and started with up.sh. Promote =
   start (or reuse), wait for APP_HEALTH, switch `<label>.<domain>` in one
   SQLite write (a `manual` row, which replaces the scan's), then the old one
   drains 60 s and is stopped; promoting `dev` hands the name back to the
   scan. A version that does not answer is stopped and the name never moves.
   Table `versions` in routes.db; each running version is an `apps` row
   (desired up) so the supervisor restarts it, set to desired down before a
   Stop or a drain's end so it is never started again. Version names carry
   the project's access level. At most `COVE_MAX_VERSIONS` (3) per project;
   `COVE_VERSION_DRAIN` (60 s). API `Query::AppVersions` / `AppVersionAct`,
   `cove versions <host> …` as root, and Run / Promote / Stop in the Git
   window. Measured on a throwaway multiuser: 352 requests every 100 ms
   across promote v1, promote v2, rollback, back to dev: 352 × 200, no 502.
   Open: a private version name opens only to its owner and admins (not to
   people the project is shared with), and APP_PORT changes in the working
   copy reach `<label>--dev` only once `dev` is promoted again.
4. **Litestream in the stack**, then the routes and session databases stream
   to S3; a new box restores them in one command.
5. **Sign-in and gates in Cove**: OIDC client (auth.ndexr.io or the person's
   own provider) next to PAM, sessions in SQLite, per-route access levels.
   **Built 2026-12-01** (`app/src/server/auth.rs` + `auth/`): sessions in
   `/var/lib/cove/auth.db` (SHA-256 of the cookie, 12 h sliding, 30 days at
   most, survive a restart; cookie Lax, Secure, Domain = the box's domain);
   `routes.access` from `.cove/app.env` APP_ACCESS = public | signed_in
   (`login`) | owner (default) | admin | password, APP_PUBLIC=1 still public;
   page passwords as argon2id, set by Query::SitePassword, a per-name HMAC
   cookie, 5 wrong tries per address in 10 minutes; `oidc-*` keys in
   multiuser.conf (code flow, PKCE, state cookie, nonce, RS256/ES256 against
   the JWKS, iss/aud/azp/exp/email_verified, email map or local-part). `auth =
   proxy` unchanged. Checked on a throwaway front (`server/multiuser/harness.rs`)
   against a mock provider. Open: PAM sign-in end to end (needs a test
   account's password); projects under the same domain are same-site with
   Cove, so a project's owner can set cookies for the domain (cookie tossing):
   give untrusted owners a separate domain.
6. **Shiny sites as modules of a domain host** (operator, 2026-12-01: "cove
   to be able to manage a shiny app on a domain and to have other subdomains
   of it as modules inside of the same domain ... framework routing logic
   which must remain consistent with cove framework management and
   networking"). Cove runs one Shiny **domain host** per domain and owner, a
   port app like any other (`APP_FRAMEWORK=shiny-host`, `APP_DOMAIN`), as
   that owner; per owner keeps tenants out of each other's process. A
   subdomain project with `APP_KIND=module` is a module inside it: its route
   row is `kind='module'`, `via='<domain>@<owner>'`, and takes the port from
   the domain host's row, so moving or restarting the host moves every
   module with it. The host picks the module from the forwarded Host, as
   `src/app.r` `.route()` does today for every host at once. The apex keeps
   its own framework (ndexr.io stays a Node app). The R router serves fewer
   hosts each week until none.
   **Built 2026-12-01, not routed.** `scripts/shiny-host/host.R` is the domain
   host: it evaluates `src/app.r`'s own options, imports and definitions
   (`.route`, `.load_module` with its mtime hot reload, env_mask, the
   load-failure banner), skips the console's process duties (console_sessions
   heartbeat, registry upkeep, warming all domains, the run reaper,
   http_headers rows), and replaces `tenant_pool` with the member set. Nothing
   in `src/r` or `app.r` changed. Its home is
   `/var/lib/cove/hosts/<owner>/<domain>/.cove/`: `app.env` (`APP_KIND=port
   APP_FRAMEWORK=shiny-host APP_DOMAIN APP_OWNER APP_PORT APP_HEALTH=/
   APP_PUBLIC=0`), `run.sh` (execs `scripts/shiny-host/run.sh`: the stack's
   `env/r4.6_py3.13-release`, the console's environment for the operator's
   domains and the tenant container's for everyone else's), and Cove's
   `up.sh`/`down.sh` starters verbatim. Members are the owner's module sites
   under the domain whose `.cove/app.env` says `APP_DOMAIN=<domain>`, re-read
   every 30 s; `GET /` by loopback address lists them.
   `scripts/shiny-host/convert.py <site-dir>... [--dry-run]` adds
   `APP_DOMAIN` (keeps `APP_KIND=module` and access lines, never touches
   `module.r`) and creates the domain host once, its port by Cove's rule from
   the top of 8830-8999. Survey (`docs/shiny-sites-survey.md`): all 139
   module sites in 13 domain hosts answer 200. Pilot: `drennanfreddy/ndexr.io`
   on 127.0.0.1:8999 serves birds, brand, rocks and nrps with the router's
   page and session. Open: Cove's `taken_ports` and routes scan read
   `/var/lib/cove/hosts`; the supervisor starts the hosts; the operator flips
   each vhost; `src/r` + `app.r` ship in the stack before the repo checkout
   can go; Postgres readers move with step 8.
7. **DNS and edge in the CLI** (built 2026-12-01 in the ndexr crate,
   `src/net/{dns,edge,resolve}.rs`; not yet released by `ndexr dist`).
   - `ndexr dns ensure <apex> --target <ip[,ip]|edge>` writes A (and AAAA
     only when the target has IPv6; a stale AAAA is deleted) for `<apex>` and
     `*.<apex>` in whichever Route 53 zone owns them (longest zone-name suffix
     on a label boundary; two zones with one name stop with both ids and
     `--zone-id`). No zone is created without `--create-zone`. `show <apex>`
     prints Route 53's records beside what the zone's name server, 1.1.1.1
     and 8.8.8.8 answer (own UDP client: no `dig` needed). `set` / `delete`
     for one record set. Every write prints the exact change batch;
     `--dry-run` stops there; a second run sends nothing. Site settings
     `dns.ttl`, `dns.resolvers`, `edge.ipv4`, `edge.ipv6`.
     `ndexr aws managed` now calls it (its `ndexr.io` literal is
     `platform.brand_domain`). Live check: one TXT at
     `_ndexr-dns-selftest.ndexr.io` set, read back from ns-908.awsdns-49.net,
     deleted, gone. Found: `ndexr.io` has an AAAA but `*.ndexr.io` has none,
     so IPv6-only visitors reach the apex but no project
     (`ndexr dns ensure ndexr.io --target edge --dry-run` shows the one
     UPSERT that would fix it; not sent).
   - `ndexr edge plan [--router u@host] [--ports 443,80,22]` prints this
     box's unit (autossh `-R` per port), the clear-stale drop-in and script,
     and the router's authorized_keys line (forward-only), sshd keepalive and
     nginx `stream` servers with PROXY protocol, from site settings
     `edge.*`. Checked against the live tunnel and router: every directive
     matches except `StrictHostKeyChecking=accept-new` (live: `no`, which
     pins nothing) and the unit's Description. `edge apply-local` installs
     the box side with sudo; it refuses to overwrite a differing unit or to
     leave a foreign drop-in in place without `--replace`, and `--root DIR`
     writes the files elsewhere without systemctl. Not run on this box.
   - Wildcard TLS: `Caddy-route53/2.11.9` in the stack kit (xcaddy 0.4.7 +
     caddy-dns/route53 v1.6.3, CGO off, static; its own module name so
     `ml Caddy` stays the plain build). Built here with `ndexr stack extend
     build` in 8 min; `caddy list-modules` lists `dns.providers.route53`.
     The Caddyfile `cove setup-front` would write for a box that holds its
     domain's Route 53 zone (the AWS default chain: AWS_PROFILE, ~/.aws or
     an instance role with `route53:ChangeResourceRecordSets` and
     `ListResourceRecordSets` on that zone, `GetChange`, `ListHostedZonesByName`);
     `caddy adapt --validate` passes it:

     ```
     {
     	on_demand_tls {
     		ask http://127.0.0.1:8788/__tls/ask
     	}
     }

     # DNS-01: a certificate for *.example.org and one for example.org,
     # issued once, whatever the number of projects.
     example.org, *.example.org {
     	tls {
     		dns route53 {
     			max_retries 10
     		}
     		resolvers 1.1.1.1 8.8.8.8
     	}
     	reverse_proxy 127.0.0.1:8788 {
     		header_up X-Forwarded-Host {host}
     	}
     }

     # Any other name pointed here: on demand, as before.
     https:// {
     	tls {
     		on_demand
     	}
     	reverse_proxy 127.0.0.1:8788 {
     		header_up X-Forwarded-Host {host}
     	}
     }

     http:// {
     	redir https://{host}{uri} permanent
     }
     ```
     Open: `cove setup-front` writing this when told the box holds the zone
     (Cove's Rust, left to Cove's agents); deeper names
     (`<label>--<ver>.<domain>` is one label, so the wildcard covers it).
8. **Logs and analytics to Parquet + DuckDB** (`nginx_requests` 6.6 GB,
   `ip_location` 1.5 GB, snapshots, `unibuild_steps`, `loop_runs`: about 9.5 of
   Postgres's 11 GB), then the serving tables move owner by owner. Postgres
   stops when its last reader has moved.
   **Phase A built 2026-12-01** (`ndexr analytics`, `crate/src/analytics/mod.rs`;
   layout and schemas in ndexr.ndexr.io `docs/analytics-parquet.md`): one Spec
   per table, `<analytics.dir>/<table>/date=YYYY-MM-DD/part-*.parquet` (zstd,
   `schema_version` column), local mirror `/data/ndexr/analytics`, synced to
   `s3://ndexr/analytics`. `export` copies finished days from Postgres and
   skips days whose parts already hold Postgres's count; `verify` compares
   per day. Exported and checked per day with DuckDB: `system_snapshots`
   183,252 rows over 217 days (600 MB in Postgres, 34 MB Parquet; one day's
   payload md5 identical) and `nginx_requests` 24,559,045 rows over 156 days (6.6 GB, 100 MB). 373 objects, 137 MB at `s3://ndexr/analytics`.
   Dual-write: `ndexr ingest nginx-logs` and `ndexr snapshot` append the same
   rows to an hourly spool, one part per writer per closed hour
   (`analytics.dual_write`, default on), Postgres writes unchanged; live once
   the binary is installed (host loop) and platform-loop is recreated with the
   `/data/ndexr/analytics` mount added to compose.yml. Reader proof:
   `fleet_traffic` (stats.ndexr.io) reads Parquet with DuckDB when
   `NDEXR_ANALYTICS_READ=parquet` (off; /eblib has no duckdb), same numbers as
   Postgres for 2026-06-15..22. ip_location is reference data, not a log:
   it goes to a per-box SQLite file (range lookup by `ip_start`), not Parquet.
   Phases B (switch readers) and C (stop Postgres writes, drop tables) are
   operator decisions.
   **Dual-write live 2026-12-02** (0.0.182: host loop 17:40 UTC, platform-loop
   17:50 UTC). **Checked 2026-12-04:** `nginx_requests` 26,388,648 rows, every
   day equal to Postgres. `system_snapshots` holds every Postgres row plus 16
   whose Postgres insert failed (`capture_snapshot`: "unnamed prepared
   statement does not exist" through PgBouncer), so Parquet is the fuller
   record. 2026-12-01 had fallen between the export and dual-write; exported.
   The start day needed two hand fixes, both boundary effects of `export`
   cutting part-pg at the first dual-written row: 7 nginx rows in the
   boundary second 17:40:21 (ingested before dual-write began) added to
   part-pg, and one snapshot dropped from part-pg that the dual-written part
   held 1 µs later. That µs is R's: loop.r writes Postgres through POSIXct (a
   double), the Parquet copy keeps chrono's exact µs, so about half of
   Postgres's snapshot times are 1 µs early. Only a writer's first day has a
   boundary; later days are dual-written whole.

A box meets (a) and (b) after steps 1-5 for port apps; step 6 brings the Shiny
sites along.

## Found on the way (2026-12-01)

- The per-person landing apps (`<person>.ndexr.io`, about 40) run as the
  person inside transient logind session scopes (`session-cNNN.scope`) and
  die when the scope ends: six went from 200 to refused between 21:36 and
  21:41 UTC, with a batch of scopes deactivated at 21:41:34. With routes and
  the supervisor on, each is started again as the person (by design; the
  test run that saw them go was stopped before showing it).
- A route's `project_dir` is the person's path (`/home/<person>/ndexr/src/
  domains/...`, a bind mount), which a run-as account (ubuntu) cannot walk:
  bash resolves `./x` through $PWD. The supervisor runs from the same folder
  under the account's own home (matched by device and inode).

- `ndexr-nginx-overlay.sh` copies only `find -maxdepth 2` `nginx.conf` files:
  the 230 owner-nested vhosts are never overlaid from source.
- Let's Encrypt private keys were 0644 (readable by every account on the
  box); set to 0640 group ubuntu the same day.
- The compose `certbot` container exits 1; renewal rests on the host
  `certbot.timer` alone.
- `cove multiuser`'s root scripts (`route-app.sh`, `deploy-app.sh`,
  `set-access.sh`) still shell into the root repo's R (`target.r`,
  `site_provision.r`); they retire with step 6.
