# Security

## Reporting a vulnerability

Please report security issues privately via
[GitHub Security Advisories](https://github.com/AiGigsme/dotdna/security/advisories/new)
("Report a vulnerability" on the Security tab) rather than a public issue.
You should get an acknowledgement within a few days; fixes land as a new
release with notes here.

## Threat model (honest version)

DotDNA is a control plane for systems **you** operate, and it is only as
strong as the trust asymmetry between it and what it watches
(see `docs/BLUEPRINT.md`, bypass taxonomy B1–B11):

- The bundled HTTP server is a **stdlib, demo-grade server with no TLS**.
  Put it behind your platform's TLS and access control when exposed.
- A shared `DOTDNA_TOKEN` authenticates operators; per-actor tokens plus
  `DOTDNA_REQUIRE_SIGNED=1` (HMAC) authenticate reporting actors. There is
  no per-user account system.
- The hash chain makes ledger tampering **evident**, not impossible: a
  writer with store access can rewrite and re-chain. Keep the store
  directory (`0600` files, `0700` dir) outside the watched agents' write
  reach, and prefer a second copy (tap/alert file) off-box.
- Enforcement exists only where a program wraps calls with `guard()` or
  honors a decision. Fire-and-forget reporting clients fail open by
  design (monitoring must not break the host); the `watch` supervisor's
  stop command runs with your user's privileges — only wire commands you
  trust.
- Secrets in dots: tap copies are redacted, but the main ledger keeps
  operator-supplied fields. Don't put credentials in dot fields.

## Supported versions

Only the latest release is supported with security fixes.
