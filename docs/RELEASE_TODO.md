# DotDNA — public-release todo list

Produced by a first-load audit (2026-12-12): fresh copy of this repo (no
`target/`, no `.git`) built and run as a stranger would — default
invocation, `report` with no store, `serve` with no token, all pages
fetched. Checkboxes are release gates; checked items were fixed during
the audit.

## P0 — blockers (do not flip public without these)

- [x] **README.md** — was missing entirely. Added: quickstart, opt-in
  models, controls, env table, honest limits.
- [x] **LICENSE** — was missing (Cargo claimed MIT with no file; the same
  trap that failed a sibling project's first release). Added MIT.
- [ ] **Create the public GitHub repo** (`AiGigsme/dotdna`) and push this
  standalone history. Until then there is nowhere public to land.
- [ ] **`Cargo.toml` release metadata** — add `repository` (and
  `homepage`/`documentation` if wanted) once the repo exists; verify
  with `cargo publish --dry-run` *if* publishing to crates.io is elected
  (decide: crates.io vs GitHub-release-only first).
- [ ] **Pin down MSRV honestly** — `rust-version = "1.95"` is currently
  asserted, not measured. Code uses edition 2024 + let-chains; build on
  the oldest plausible toolchain, then set `rust-version` to what
  actually compiles (or document "requires Rust ≥1.95" in README).
- [ ] **CI workflow** — `.github/workflows` running
  `cargo test`, `cargo clippy --all-targets -- -D warnings`,
  `cargo fmt --check` on Linux + macOS. (Sibling projects all have this;
  its absence is visible on day one.)
- [ ] **Tag + release notes** — version tag matching `Cargo.toml`,
  `CHANGELOG.md` entry, release asset (binary tarball) + `SHA256SUMS`
  following the sibling-project release recipe; smoke the *downloaded*
  binary, not just `cargo run`.

## P1 — first-load polish (off-putting things found in audit)

- [x] **Favicon 404** — browsers got a JSON 404 and a blank tab icon.
  Now serves a small inline SVG at `/favicon.ico`.
- [x] **`report` on a missing store silently succeeded** with
  "verified 0 dots". Now errors with the fix ("run serve first, or pass
  a path").
- [ ] **Dashboard token error affordance** — with a token configured and
  none entered, the error text lands inside the "dots:" counter.
  Make it an explicit "enter your token" hint instead.
- [ ] **Scrub local paths from served HTML** — `containment_map.html`'s
  changelog comment names a `Downloads/…(1).html` original. Harmless but
  looks unfinished in view-source on a public page.
- [ ] **`reference/` warning** — the vendored Python dashboard uses the
  token-in-URL pattern this project deliberately diverged from. Add a
  one-line "legacy reference — do not deploy" banner at the top of
  `reference/README.md` so skimmers don't copy it.
- [ ] **Screenshots in README** — containment map, dashboard mid-block,
  and the `demo` S1–S10 terminal output. First-load trust is visual.
- [ ] **`--help`/`-h`** — currently falls into "unknown command" + usage
  with exit 2 (works, reads like an error). Treat as a first-class help
  path with exit 0.
- [ ] **`CHANGELOG.md`** — Unreleased section now; cuts the first-release
  notes work in half later.
- [ ] **Claims hygiene pass** — containment page lines like "real
  frontier labs today ≈ SL2" and the SL≥3 banner are the author's
  framing (glossary cites RAND tiers). Before public debate, keep the
  citations adjacent to the claims or soften to first-person framing.
- [ ] **Startup log order** — heartbeat line prints before the replay
  line; swap so the story reads store → heartbeat → checklist → listen.

## P2 — nice to have at/after launch

- [ ] Shell completions (`dotdna` subcommands) and/or a man page.
- [ ] `SECURITY.md` — reporting channel + the honest threat model
  (demo-grade HTTP server; put TLS/access control in front).
- [ ] Replit deploy guide for the Rust binary (the Python original's
  home turf; current `reference/` config is Python-only).
- [ ] macOS signed/notarized binary if distributing `.app`-adjacent
  assets (sibling recipe exists; needs a Developer ID).
- [ ] Dashboard live streaming (SSE) replacing 4 s polling.
- [ ] Accessibility pass on containment SVG (keyboard-focusable
  boundaries, `role`/`aria-label` on toggles).

## Already good on first load (verified in audit — keep)

- Default invocation (`cargo run`) runs the demo and lights up S1–S10 —
  a stranger sees the whole product work in one command.
- Fully offline after first build: no CDN, no webfonts, no external
  requests from dashboard or containment page.
- Loopback first run needs zero configuration; non-loopback without a
  token refuses to bind with a clear fail-closed message.
- `serve` startup prints a deploy checklist (token/actor/alert/heartbeat
  presence) without leaking secret values.
- `demo` writes its sample ledger to the temp dir and prints the path;
  it does not pollute the repo (store files are gitignored).
- Python `clients/report_dot.py` and the original `reference/` client
  both work against the Rust server unchanged.
