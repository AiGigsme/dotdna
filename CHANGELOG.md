# Changelog

All notable changes to DotDNA are recorded here. Format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added
- Windows support: CI and release builds on windows-latest, `cmd /C`
  stop-command execution in `watch`, Windows install notes in README.

## [0.1.0] - 2026-12-12

First public release: a standalone Rust fence (tracking, reviewable policy,
auto-lockdown) for your own agents, reconstructed and extended from the
original Python `dotdna.py` / `dot_auto.py` (vendored under `reference/`).

### Added

- Core fence (`src/fence.rs`): `dot()` + `guard()` — a blocked call never
  runs; plausibility returns `GuardOutcome::Faked`. Nine controls
  (pass/skip/lock/inhibit/bit-toss/shunt/plausibility/tap + CPU/actor/cap/
  field scoping), armed-but-inert global gates, seeded starter rules.
- Hash-chained JSONL ledger (`src/store.rs`): tamper-evident, replay of
  locks/spend/globals after restart; forensic tap store with secret
  redaction.
- Meters (`src/meters.rs`): reserve-then-settle per-actor budgets and an
  attempt-based loop guard (failures count).
- Manager server (`src/server.rs`): stdlib HTTP dashboard, containment
  map at `/containment`, `/api/dot` collector accepting both Rust and
  original-Python client shapes, per-actor bearer tokens, optional
  HMAC-SHA256 signed dots, fail-closed non-loopback bind.
- Alerts + dead-man heartbeat (`src/alerts.rs`): log/file/HTTP-webhook
  sinks on blocked dots; `<store>.heartbeat` staleness file.
- External supervision (`src/watch.rs`): `dotdna watch <log.jsonl>`
  tails any program's action log and enforces budgets/loop guards from
  outside it, with an operator-supplied stop command.
- Programs: `demo` (S1–S10 live scenarios), `report` (ledger report),
  `verify` (chain check), `serve`/`manager`, `watch`, `alert-test`.
- Clients: `clients/report_dot.py` v2 (actor token + optional signing,
  v1-compatible).
- Containment map (updated single-file HTML explainer, served by the
  binary at `/containment`; works fully offline).
- MSRV measured at Rust 1.88 (36 tests pass on 1.88.0 and stable).
