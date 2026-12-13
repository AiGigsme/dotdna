# Deploying DotDNA on Replit

Status: guide written from the original Python deployment notes; the Rust
binary path below is **not yet exercised on Replit itself** — treat the
Replit-side steps as adapt-in-UI, and the DotDNA env contract as exact
(it is the same server you run locally).

## Shape

One dedicated Repl running the monitor as a Reserved VM web server;
your other sites report dots up to it with
[`clients/report_dot.py`](../clients/report_dot.py). The monitor only
sees what is reported to it there — deep local sensing (guard wrappers,
`watch`) belongs on machines you own.

## Steps

1. Create a blank Repl, add the Rust module, and drop this repo in.
   Run command (adapt to the Repl's generated `.replit`):

   ```sh
   cargo build --release && DOTDNA_HOST=0.0.0.0 ./target/release/dotdna serve
   ```

   Expose local port `8787` externally on `80` (`[[ports]]` in `.replit`).
2. Set Secrets: `DOTDNA_HOST=0.0.0.0`, `DOTDNA_TOKEN=<long random string>`.
   The server refuses a non-loopback bind without a token — that refusal
   is the tell if a secret didn't propagate.
3. Publish as **Reserved VM**, app type **Web server** (Autoscale
   scales to zero and kills an always-on monitor).
4. **Re-add the same Secrets in the deployment's own secrets pane** —
   published-app secrets do not sync from the workspace. This is the
   classic "deployed but 401 / won't bind" trap.
5. Restrict who can open the published app to just you in Publish
   settings. The token guards actions (`/api/*` POSTs, `/api/state`,
   `/stream`); Replit access control guards the page view.
6. Wire each reporting site with its own env:
   `DOTDNA_URL=https://<monitor>.replit.app`, `DOTDNA_TOKEN=<same>`, and
   optionally `DOTDNA_ACTOR_TOKEN` / `DOTDNA_SIGN=1` with the matching
   `DOTDNA_ACTOR_TOKENS` entry on the monitor.

## Caveats carried over from the Python deployment

- The ledger file (`dots.jsonl`) lives on the deployment filesystem and
  resets on redeploy — fine for a live view; point `DOTDNA_STORE` at
  durable storage (or accept the reset) for forensic history.
- Reserved VM is a fixed cost whether or not anyone is watching. That is
  the price of always-on.
- Open the dashboard and enter the token in the page's token field
  (header-only auth). Never put the token in a URL.
