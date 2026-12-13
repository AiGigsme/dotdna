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
- [x] **Create the public GitHub repo** — DONE 2026-12-12:
  https://github.com/AiGigsme/dotdna (public, main pushed, CI green).
- [x] **`Cargo.toml` release metadata** — `repository` +
  `documentation` set; `cargo publish --dry-run` passes clean (35 files,
  builds). Decision: **GitHub-first for v0.1.0**; name `dotdna` is
  unregistered on crates.io, so publishing later is one command + token.
- [x] **Pin down MSRV honestly** — `rust-version = "1.95"` is currently
  asserted, not measured. Code uses edition 2024 + let-chains; build on
  the oldest plausible toolchain, then set `rust-version` to what
  actually compiles (or document "requires Rust ≥1.95" in README).
- [x] **CI workflow** — `.github/workflows` running
  `cargo test`, `cargo clippy --all-targets -- -D warnings`,
  `cargo fmt --check` on Linux + macOS. (Sibling projects all have this;
  its absence is visible on day one.)
- [x] **Tag + release notes** — `v0.1.0` tag matching `Cargo.toml`,
  `CHANGELOG.md` entry, release asset (binary tarball) + `SHA256SUMS`
  following the sibling-project release recipe; smoke the *downloaded*
  binary, not just `cargo run`.

## P1 — first-load polish (off-putting things found in audit)

- [x] **Favicon 404** — browsers got a JSON 404 and a blank tab icon.
  Now serves a small inline SVG at `/favicon.ico`.
- [x] **`report` on a missing store silently succeeded** with
  "verified 0 dots". Now errors with the fix ("run serve first, or pass
  a path").
- [x] **Dashboard token error affordance** — with a token configured and
  none entered, the error text lands inside the "dots:" counter.
  Make it an explicit "enter your token" hint instead.
- [x] **Scrub local paths from served HTML** — `containment_map.html`'s
  changelog comment names a `Downloads/…(1).html` original. Harmless but
  looks unfinished in view-source on a public page.
- [x] **`reference/` warning** — the vendored Python dashboard uses the
  DONE in sprint: legacy banner added at top of `reference/README.md`.
  token-in-URL pattern this project deliberately diverged from. Add a
  one-line "legacy reference — do not deploy" banner at the top of
  `reference/README.md` so skimmers don't copy it.
- [x] **Screenshots in README** — containment map, dashboard mid-block,
  and the `demo` S1–S10 terminal output. First-load trust is visual.
- [x] **`--help`/`-h`** — currently falls into "unknown command" + usage
  with exit 2 (works, reads like an error). Treat as a first-class help
  path with exit 0.
- [x] **`CHANGELOG.md`** — Unreleased section now; cuts the first-release
  notes work in half later.
- [x] **Claims hygiene pass** — containment page lines like "real
  frontier labs today ≈ SL2" and the SL≥3 banner are the author's
  framing (glossary cites RAND tiers). Before public debate, keep the
  citations adjacent to the claims or soften to first-person framing.
- [x] **Startup log order** — heartbeat line prints before the replay
  line; swap so the story reads store → heartbeat → checklist → listen.

## P2 — nice to have at/after launch

- [x] Shell completions (`dotdna` subcommands) and/or a man page.
- [x] `SECURITY.md` — reporting channel + the honest threat model
  (demo-grade HTTP server; put TLS/access control in front).
- [x] Replit deploy guide for the Rust binary (the Python original's
  home turf; current `reference/` config is Python-only).
- [ ] macOS signed/notarized binary if distributing `.app`-adjacent
  assets (sibling recipe exists; needs a Developer ID).
- [x] Dashboard live streaming (SSE) replacing 4 s polling.
- [x] Accessibility pass on containment SVG (keyboard-focusable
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

## Sprint completion notes (2026-12-12)

- MSRV measured: **Rust 1.88.0 passes all tests**; `rust-version = "1.88"`.
- crates.io decision: **GitHub-first for v0.1.0.** The name `dotdna` is
  currently unregistered on crates.io (API 404), so publishing remains
  possible later; `cargo publish --dry-run` result recorded in the
  release commit history. No crate was published in this sprint.
- macOS notarization: **deferred deliberately** — this is a CLI binary,
  not a bundled app; Gatekeeper friction is documented in the release
  notes instead of pretending a bare-binary notarization flow exists.
- SSE: implemented (`GET /stream`, header-authenticated fetch-stream in
  the dashboard; polling removed).
- Windows (2026-12-13): CI windows-latest/MSVC green; verified on a real
  Windows 10 PC (GNU toolchain): 40/40 tests, release build, demo,
  serve+emit+status over HTTP, and `watch` budget trip executing a
  stop command via `cmd /C` (`.bat` proof file created). Release asset
  for Windows ships from the next tag.
