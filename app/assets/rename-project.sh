#!/usr/bin/env bash
# rename-project.sh <from> <to> <user> <account> <dir> <admin:0|1> - give a
# published project a new name, on disk, in the registry and on the web
# (Query::ProjectRename; operator, 2026-12-09: "rename a site nasa.ndexr.io to
# roman.ndexr.io by right clicking on the domain tab, and then having that
# rename actually across nginx and live").
#
# Run as root by `cove multiuser`, as a job whose lines are its log. In order,
# so the site answers at every step - the old vhost keeps proxying to the same
# port until the new name serves:
#
#   1. check: <from> is <user>'s (or an admin asks), <to> is free everywhere;
#   2. move the folder, and write <to> wherever the project names <from>;
#   3. publish <to> as Publish does (provision_start, same access level) and
#      wait for its vhost;
#   4. route <to> to the app's port (route-app.sh), when it is an app on one;
#   5. give up <from> - registry and ownership - and leave its address as a
#      301 to <to>, so links and bookmarks keep working. The old vhost is kept
#      in nginx/retired/.
set -euo pipefail
from="${1:?from}" to="${2:?to}" user="${3:?user}" account="${4:?account}" dir="${5:?dir}" admin="${6:-0}"
re='^[a-z0-9][a-z0-9.-]+\.[a-z]+$'
[[ "$from" =~ $re && "$to" =~ $re ]] || { echo "not a domain: $from or $to"; exit 2; }
# A name of our own outside ndexr.io (crochet.ndexr.io -> yarnvm.com, operator,
# 2026-12-17): an admin's rename, and only to a name whose zone Route 53 already
# hosts. provision_start registers a name it cannot find, and a rename must
# never buy one.
if [[ "$to" != *.ndexr.io ]]; then
  [[ "$admin" == 1 ]] || { echo "$to: only names under ndexr.io are renamed to from Cove"; exit 2; }
  zone="$(runuser -u ubuntu -- aws route53 list-hosted-zones-by-name --dns-name "$to." --max-items 1 \
    --query 'HostedZones[0].Name' --output text 2>/dev/null || true)"
  [[ "$zone" == "$to." ]] || { echo "$to: no Route 53 zone of ours hosts it - register the name first"; exit 2; }
fi
[[ "$from" != "$to" ]] || { echo "the name is the same"; exit 2; }
[[ "$user" =~ ^[a-z0-9_][a-z0-9_-]*$ && "$account" =~ ^[a-z0-9_][a-z0-9_-]*$ ]] || { echo "not a user"; exit 2; }
ROOT=/home/ubuntu/ndexr
[[ -d "$dir" && "$(basename "$dir")" == "$from" ]] || { echo "$from has no folder at $dir"; exit 2; }
for d in "$ROOT/src/domains/$to" "$ROOT"/src/domains/*/"$to"; do
  [[ -e "$d" ]] && { echo "$to already has a folder ($d)"; exit 2; }
done
[[ -e "$ROOT/nginx/sites-enabled/$to" ]] && { echo "$to is already served"; exit 2; }
new="$(dirname "$dir")/$to"

# The platform's R, as the platform account: the registry is its.
platform_r() {
  local r rc=0
  r="$(runuser -u ubuntu -- mktemp -p /home/ubuntu/tmp rename.XXXX.R)"
  cat > "$r"
  chown ubuntu "$r"
  runuser -u ubuntu -- bash -c "
    set -o pipefail
    cd '$ROOT'; set -a; . ./.env; set +a
    case \"\${POSTGRES_HOST:-}\" in postgres|pgbouncer) export POSTGRES_HOST=127.0.0.1 ;; esac
    [[ \"\${POSTGRES_DIRECT_HOST:-}\" == postgres ]] && export POSTGRES_DIRECT_HOST=127.0.0.1
    export NDEXR_HOST_LOCAL=1 LANG=C.UTF-8 R_LIBS=/opt/ndexr/eblib/x86_64-pc-linux-gnu/R-4.6.1-foss-2024a
    set +u; . /opt/ndexr/stack/use.sh >/dev/null 2>&1; module load R/4.6.1-foss-2024a >/dev/null 2>&1
    Rscript --no-save '$r' 2>&1 | grep -v -e 'pool>' -e 'OpenTelemetry'
  " || rc=$?
  rm -f "$r"
  return $rc
}

echo "1/5 checking $from and $to"
said="$(platform_r <<RS
options(box.path = "$ROOT/src")
box::use(reg = r/domains/registry, pg = r/connections/postgres)
email <- tryCatch({
  con <- pg\$connection_postgres_direct(); on.exit(pool::poolReturn(con), add = TRUE)
  r <- DBI::dbGetQuery(con, "SELECT email FROM ndexr_users WHERE lower(username) = lower(\$1) LIMIT 1", params = list("$user"))
  if (nrow(r)) r\$email[[1]] else ""
}, error = function(e) "")
if (!nzchar(email)) { cat("no ndexr account named $user\n"); quit(status = 3) }
owner <- reg\$domain_owner("$from")
if (!identical("$admin", "1") && length(owner) && nzchar(owner) && tolower(owner) != tolower(email)) { cat("$from is not yours to rename\n"); quit(status = 3) }
other <- reg\$domain_owner("$to")
if (length(other) && nzchar(other) && tolower(other) != tolower(email)) { cat("$to belongs to someone else\n"); quit(status = 3) }
lvl <- tryCatch(reg\$domain_access_level("$from"), error = function(e) "owner")
if (!lvl %in% c("public", "login", "owner")) lvl <- "owner"
cat("ok", if (length(owner) && nzchar(owner)) owner else email, lvl, "\n")
RS
)" || { echo "$said"; echo "nothing was changed"; exit 3; }
read -r ok email access <<<"$(printf '%s\n' "$said" | grep '^ok ' | tail -n1)"
[[ "${ok:-}" == ok && -n "${email:-}" ]] || { echo "$said"; echo "nothing was changed"; exit 3; }
echo "  $from is $email's, open to: $access"

echo "2/5 moving the folder to $new"
runuser -u ubuntu -- mv "$dir" "$new"
# Every text file that names the old host names the new one. Bulk and build
# output, history and logs stay as they are.
esc="$(printf '%s' "$from" | sed 's/[.]/\\./g')"
n=0
while IFS= read -r -d '' f; do
  if grep -qIF -- "$from" "$f"; then
    runuser -u ubuntu -- sed -i "s/$esc/$to/g" "$f"
    n=$((n + 1))
  fi
done < <(find "$new" \( -name .git -o -name node_modules -o -name target -o -name supporting_docs -o -name dist -o -path "$new/.cove/run" \) -prune -o -type f -size -2M -print0)
echo "  $n file(s) now say $to"
# Outside ndexr.io the session cookie does not reach the site, so signing in
# comes back through /__handoff. Provisioning keeps the nginx.conf it finds, and
# one written for a *.ndexr.io name has none (referral #1248). The block is
# site_provision.r's.
conf="$new/nginx.conf"
if [[ "$to" != *.ndexr.io && -f "$conf" ]] && ! grep -q '/__handoff' "$conf"; then
  with="$(handoff="$(cat <<'NGINX'
  location = /__handoff {
    proxy_pass            http://127.0.0.1:9099/__handoff_consume$is_args$args;
    proxy_pass_request_body off;
    proxy_set_header      Content-Length    "";
    proxy_set_header      X-Original-Host   $host;
    proxy_set_header      Cookie            "";
    proxy_connect_timeout 1s;
    proxy_read_timeout    2s;
    proxy_pass_header     Set-Cookie;
  }
NGINX
)" awk '/^}/ { tls = 0 } /^[ \t]*listen[^;]*443/ { tls = 1 }
    tls && !done && /^[ \t]*location \/ \{/ { print ENVIRON["handoff"]; done = 1 } { print }' "$conf")"
  if grep -q '/__handoff' <<<"$with"; then
    printf '%s\n' "$with" > "$conf"
    echo "  nginx.conf: people can sign in on $to"
  else
    echo "  nginx.conf has no 'location /' to put the sign-in hand-off before - add location = /__handoff by hand"
  fi
fi
if runuser -u ubuntu -- git -C "$new" remote get-url origin >/dev/null 2>&1; then
  url="$(runuser -u ubuntu -- git -C "$new" remote get-url origin)"
  runuser -u ubuntu -- git -C "$new" remote set-url origin "${url//\/$from.git//$to.git}"
  echo "  its repository is now ${url//\/$from.git//$to.git}"
fi
if [[ -d "/srv/ndexr/sites/$from" && ! -e "/srv/ndexr/sites/$to" ]]; then
  mv "/srv/ndexr/sites/$from" "/srv/ndexr/sites/$to"
fi

echo "3/5 publishing $to"
said="$(platform_r <<RS
options(box.path = "$ROOT/src")
box::use(sp = r/users/site_provision)
r <- sp\$provision_start("$to", "$email", access = "$access", category = "Cove")
cat("run", if (is.list(r) && !is.null(r\$id)) as.character(r\$id) else "", "\n")
RS
)" || { echo "$said"; echo "publishing $to failed - the folder is at $new; https://$from/ still serves"; exit 1; }
run="$(printf '%s\n' "$said" | sed -n 's/^run \([A-Za-z0-9._-]*\).*/\1/p' | tail -n1)"
echo "  provisioning run ${run:-?}"
# Its run ends with nginx reloaded on the new vhost: wait for that, not only
# for the file, or the old name could redirect to one nginx does not serve yet.
done_file="/srv/ndexr/host_runs/$run.done"
# Setup itself may wait 16 minutes for this network to find a new name
# (site_provision.r, 2026-12-23).
for _ in $(seq 1 440); do
  [[ -n "$run" && -f "$done_file" ]] && break
  [[ -z "$run" && -f "$ROOT/nginx/sites-enabled/$to" ]] && break
  sleep 3
done
if [[ -n "$run" ]]; then
  [[ -f "$done_file" && "$(cat "$done_file")" == 0 ]] || { tail -n 5 "/srv/ndexr/host_runs/$run.log" 2>/dev/null; echo "publishing $to did not finish - https://$from/ still serves; Publish $to again from Cove"; exit 1; }
fi
[[ -f "$ROOT/nginx/sites-enabled/$to" ]] || { echo "$to has no vhost after 22 minutes - https://$from/ still serves; Publish $to again from Cove"; exit 1; }
echo "  https://$to/ is served"

echo "4/5 routing $to"
env="$new/.cove/app.env"
[[ -f "$env" ]] || env="$new/app.env"
if [[ -f "$env" ]] && grep -qE '^[[:space:]]*APP_KIND[[:space:]]*=[[:space:]]*"?port' "$env"; then
  bash /run/cove/route-app.sh "$to" "$account" "$new" || { echo "https://$to/ is not routed yet - start the app and Up routes it; https://$from/ still serves"; exit 1; }
else
  echo "  served from module.r - nothing to route"
fi

echo "5/5 leaving https://$from/ as a redirect to https://$to/"
platform_r <<RS || echo "  the registry still lists $from - remove it by hand"
options(box.path = "$ROOT/src")
box::use(reg = r/domains/registry, ud = r/users/user_domains)
invisible(reg\$deregister_domain("$from"))
invisible(ud\$user_domains_remove("$email", "$from"))
cat("  registry: $from released\n")
RS
vhost="$ROOT/nginx/sites-enabled/$from"
if [[ -f "$vhost" ]]; then
  mkdir -p "$ROOT/nginx/retired"
  kept="$ROOT/nginx/retired/$from.$(date -u +%Y%m%dT%H%M%SZ)"
  cp -p "$vhost" "$kept"
  cert="$(grep -m1 -E '^[[:space:]]*ssl_certificate[[:space:]]' "$vhost" || true)"
  key="$(grep -m1 -E '^[[:space:]]*ssl_certificate_key[[:space:]]' "$vhost" || true)"
  {
    echo "# $from was renamed $to ($(date -u +%Y-%m-%d), Cove): every address goes there."
    echo "server {"
    echo "  listen 80;"
    echo "  listen [::]:80;"
    echo "  server_name $from;"
    echo "  include conf.d/acme.conf;"
    echo "  return 301 https://$to\$request_uri;"
    echo "}"
    if [[ -n "$cert" && -n "$key" ]]; then
      echo ""
      echo "server {"
      echo "  listen 443 ssl;"
      echo "  listen [::]:443 ssl;"
      echo "  server_name $from;"
      echo "$cert"
      echo "$key"
      echo "  include conf.d/acme.conf;"
      echo "  return 301 https://$to\$request_uri;"
      echo "}"
    fi
  } > "$vhost"
  chown ubuntu:ubuntu "$vhost" "$kept" "$ROOT/nginx/retired" 2>/dev/null || true
  unit=nginx
  systemctl cat ndexr-nginx >/dev/null 2>&1 && unit=ndexr-nginx
  runuser -u ubuntu -- /home/ubuntu/.local/bin/ndexr nginx domain-paths >/dev/null 2>&1 || true
  if nginx -t >/dev/null 2>&1 && systemctl reload "$unit"; then
    echo "  https://$from/ now sends visitors to https://$to/ (its old vhost is in nginx/retired/)"
  else
    cp -p "$kept" "$vhost"
    echo "  nginx refused the redirect - https://$from/ serves as before"
  fi
fi
echo "$from is now $to"
