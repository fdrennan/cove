# Vendored crates

`ehttp/` is ehttp 0.7.1 from crates.io (MIT/Apache-2.0), patched in
`src/types.rs` `fetch_raw_native` only, and used through `[patch.crates-io]`
in Cargo.toml:

- every native request has a connect timeout (10 s: TCP and TLS) and a
  response-head timeout (the request's own timeout, 30 s by default);
- `fetch_blocking` bounds the body as well: upstream's `with_timeout` branch
  was inverted, so a blocking fetch had no timeout at all.

Why: upstream bounds only the body. On 2026-12-23 the ndexr server stopped
answering and every request of the desktop app hung for as long as it was
down; one held the account lock and froze the window. Drop this copy once
upstream ehttp bounds connect and response.
