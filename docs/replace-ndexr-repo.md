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
| Versions side by side | None: one live tree, hot reload | — | Git versions with restore; one port per project | Two ports per project (release + dev) and a drain-then-switch with no 502 (#924) |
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
2. **App supervisor.** Cove starts every routed app at boot and restarts it on
   crash; replaces the 13 hand-made units and the bare `up.sh` processes.
3. **Versions side by side.** `dev.<host>` (a `manual` route) runs the working
   copy on a second port while `<host>` serves the release; promote = start
   the new release, wait for health, switch the route, drain the old.
4. **Litestream in the stack**, then the routes and session databases stream
   to S3; a new box restores them in one command.
5. **Sign-in and gates in Cove**: OIDC client (auth.ndexr.io or the person's
   own provider) next to PAM, sessions in SQLite, per-route access levels.
6. **Shiny sites as port apps**: one command converts a `module.r` site to
   `APP_KIND=port` running on the stack's R; the R router serves fewer hosts
   each week until none.
7. **DNS and edge in the CLI**: `ndexr dns` for any apex + wildcard;
   `ndexr edge` for a box without a public IP; Caddy DNS-01 for one wildcard
   certificate.
8. **Logs and analytics to Parquet + DuckDB** (`nginx_requests` 6.6 GB,
   `ip_location` 1.5 GB, snapshots, `unibuild_steps`, `loop_runs`: about 9.5 of
   Postgres's 11 GB), then the serving tables move owner by owner. Postgres
   stops when its last reader has moved.

A box meets (a) and (b) after steps 1-5 for port apps; step 6 brings the Shiny
sites along.

## Found on the way (2026-12-01)

- `ndexr-nginx-overlay.sh` copies only `find -maxdepth 2` `nginx.conf` files:
  the 230 owner-nested vhosts are never overlaid from source.
- Let's Encrypt private keys were 0644 (readable by every account on the
  box); set to 0640 group ubuntu the same day.
- The compose `certbot` container exits 1; renewal rests on the host
  `certbot.timer` alone.
- `cove multiuser`'s root scripts (`route-app.sh`, `deploy-app.sh`,
  `set-access.sh`) still shell into the root repo's R (`target.r`,
  `site_provision.r`); they retire with step 6.
