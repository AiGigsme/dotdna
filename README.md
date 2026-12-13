# DotDNA

[![CI](https://github.com/AiGigsme/dotdna/actions/workflows/ci.yml/badge.svg)](https://github.com/AiGigsme/dotdna/actions/workflows/ci.yml) [![Release](https://img.shields.io/github/v/release/AiGigsme/dotdna)](https://github.com/AiGigsme/dotdna/releases/latest)

**A tracking, reviewable, auto-lockdown fence for your own agents.**

Every meaningful action emits a *dot* — a span carrying one constant trace
ID. A policy engine decides pass / skip / lock / inhibit / bit-toss / shunt /
fake / tap. Wrapped calls enforce the decision physically: a blocked call
never runs. Everything lands in a hash-chained ledger you can verify,
report on, and replay after a restart.

DotDNA controls only what routes through it on machines you operate — your
agents, your model calls, your spend. That narrower thing is exactly the
exposure most people actually have, and currently the one with no unified
off switch.

## Quickstart

```sh
cargo run -- demo                  # S1–S10 live scenarios; exits non-zero on any failure
DOTDNA_TOKEN=<long-secret> cargo run -- serve
# dashboard  http://127.0.0.1:8787/
# explainers http://127.0.0.1:8787/containment
cargo run -- report [dots.jsonl]   # ledger report: verify, counts, replayed locks/spend
cargo test
```

![DotDNA dashboard: controls armed/ON and a blocked dot](assets/dashboard.jpg)

![Containment map: six boundaries vs five adversary tiers](assets/containment.jpg)

```text
$ cargo run -- demo
== S2 seeded skip rule: armed, then ON ==
  ok   global off = pass(armed)
  ok   skip ON blocks agent.net
  ok   blocked dot fired an out-of-band alert
== S4 budget $5 cap, $2/call: third call refused pre-spend ==
  ok   call 3 blocked (expected only #3)
DEMO OK — all scenarios passed
```

Requires Rust ≥ 1.88 (see `rust-version` in `Cargo.toml`; measured, not asserted). First build downloads
three crates (`serde`, `serde_json`, `sha2`); after that everything runs
offline — the dashboard and containment map are served from the binary
itself, with no CDN or font dependencies.

## How a program opts in (its code stays its own)

DotDNA is standalone. Other programs are untouched; they join by sending
dots from their own launcher/code:

- **Python / any language:** drop in [`clients/report_dot.py`](clients/report_dot.py),
  set `DOTDNA_URL`, `DOTDNA_TOKEN` (and optionally `DOTDNA_ACTOR_TOKEN` +
  `DOTDNA_SIGN=1` for per-actor HMAC-signed dots), call `report(...)`.
- **Rust:** wrap the call — `fence.guard(ctx, "agent.infer", actor, cap, cpu,
  est_cost, cost_from, || expensive_call())`. Blocked means the closure
  never runs (`DotBlocked`); plausibility returns `GuardOutcome::Faked`.
- **External supervision:** `dotdna watch their-log.jsonl --budget 5
  --stop-cmd 'kill <pid>'` tails any program's JSONL action log, dots each
  line, and on a budget/loop trip locks the actor, fires alerts, and runs
  your stop command once.

## Controls

| Control | Meaning |
|---|---|
| pass | log, allow (always-on baseline) |
| skip | refuse the action |
| lock | freeze one actor until released |
| inhibit | disable a whole capability (e.g. all `network`) |
| bit_toss | drop with probability `p` (deterministic, auditable roll) |
| shunt | redirect to an alternate target |
| plausibility | return a canned fake result; real call never runs |
| tap_dump | mirror the full payload (secrets redacted) to a forensic store |

Every rule scopes by actor / event / cap / cpu / fields. Rules can be
**armed-but-inert** first — globally off, but evaluated, so you watch
`pass(armed)` in the stream before committing to blocking. Budgets are
reserve-then-settle per actor; the loop guard counts *attempts*, including
failures, so retry storms can't hide.

## Operate it

**Install (no Rust needed):** download the tarball for your platform from
[Releases](https://github.com/AiGigsme/dotdna/releases/latest), extract,
run `./dotdna demo` to verify, then `./dotdna serve`.

**Windows:** download the `x86_64-pc-windows-msvc` tarball from
Releases, extract (`tar -xzf dotdna-*.tar.gz` in PowerShell/cmd), then
`.\dotdna.exe demo` and `.\dotdna.exe serve`. Set env in PowerShell:
`$env:DOTDNA_TOKEN = "<long-secret>"`. Stop commands under `watch` run
via `cmd /C` (e.g. `--stop-cmd "taskkill /IM yourapp.exe"`).

**Configure without code:** copy [`dotdna.example.json`](dotdna.example.json)
to `dotdna.json` next to where you run `serve` (or point
`DOTDNA_CONFIG` at a file). Set per-actor budgets, a default budget, the
loop guard, global control gates, and extra rules. Applied at startup;
ledger-recorded operator actions (dashboard toggles/locks) win on replay.

**Day-to-day commands:**

```sh
dotdna status                                   # server health + store + heartbeat age
dotdna emit agent.net --actor zeus --cap network --field dest=1.1.1.1
dotdna report                                   # ledger: verify, counts, replayed state
dotdna watch runs.jsonl --budget 5 --stop-cmd 'kill <pid>'
dotdna alert-test                               # prove alert wiring end-to-end
```

## Configuration (env)

| Var | Purpose |
|---|---|
| `DOTDNA_HOST` / `DOTDNA_PORT` | bind (default `127.0.0.1:8787`; non-loopback requires a token) |
| `DOTDNA_TOKEN` | shared secret (header only, never in a URL) |
| `DOTDNA_ACTOR_TOKENS` | `actor:token,...` per-actor tokens |
| `DOTDNA_REQUIRE_ACTOR_TOKENS=1` | reject dots from unconfigured actors |
| `DOTDNA_REQUIRE_SIGNED=1` | require HMAC-SHA256 signature per dot |
| `DOTDNA_STORE` | ledger path (default `dots.jsonl`, hash-chained, `0600`) |
| `DOTDNA_CONFIG` | config file path (default `./dotdna.json` if present; see `dotdna.example.json`) |
| `DOTDNA_URL` | server URL for `status`/`emit` client commands (default `http://127.0.0.1:8787`) |
| `DOTDNA_ALERT_FILE` / `DOTDNA_ALERT_WEBHOOK` / `DOTDNA_ALERT_LOG=0` | out-of-band alerts on blocked dots |
| `DOTDNA_HEARTBEAT_SECS` | dead-man heartbeat file (default 30) |

Try it: `cargo run -- alert-test` fires a real blocked dot through your
configured alert sinks.

## Honest limits

- A dot only governs paths routed through it. In-process `guard()` is
  enforcement; a fire-and-forget `report()` client is observation unless
  the host honors the decision.
- The hash chain makes tampering *evident*, not impossible.
- Trajectory-level detection (many innocent dots composing into harm) is
  an arms race, narrowable but never fully closed.
- No eBPF/kernel sensor and no ClickHouse scale path yet — both are
  designed-for swaps behind the `Store` trait, not built claims.
- The live dashboard is a stdlib HTTP server: demo-grade, meant to sit
  behind your platform's TLS/access control when exposed.

See [`docs/BLUEPRINT.md`](docs/BLUEPRINT.md) for the full review, bypass
taxonomy, and roadmap, and [`docs/RELEASE_TODO.md`](docs/RELEASE_TODO.md)
for the public-release checklist. The original Python implementation is
vendored under [`reference/`](reference/) as the compatibility reference
(its dashboard/API shapes are accepted additively by the Rust server).

## Development

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

## License

MIT — see [LICENSE](LICENSE).
