"""
report_dot.py (v2) — drop this into any site/program so it reports actions
UP to the central DotDNA monitor. Stdlib only. The reporting program
stays standalone and untouched by DotDNA: it opts in solely through env
vars in its own launcher.

Env:
    DOTDNA_URL          = https://<your-monitor>          (default http://127.0.0.1:8787)
    DOTDNA_TOKEN        = <shared monitor token>
    DOTDNA_ACTOR_TOKEN  = <this actor's own token, if the monitor has one
                           configured for you via DOTDNA_ACTOR_TOKENS>
    DOTDNA_SIGN         = 1  -> also send X-DotDNA-Signature: HMAC-SHA256
                               keyed by DOTDNA_ACTOR_TOKEN over the raw body
                               (required when the monitor sets
                               DOTDNA_REQUIRE_SIGNED=1)

Backwards compatible with v1: report() returns the decision dict, or None
on any failure (monitoring must never break the host program).
"""
import hashlib
import hmac
import json
import os
import sys
import urllib.error
import urllib.request

_URL = os.environ.get("DOTDNA_URL", "http://127.0.0.1:8787").rstrip("/")
_TOKEN = os.environ.get("DOTDNA_TOKEN", "")
_ACTOR_TOKEN = os.environ.get("DOTDNA_ACTOR_TOKEN", "")
_SIGN = os.environ.get("DOTDNA_SIGN", "") == "1"


def _sign(body: bytes, key: str) -> str:
    return hmac.new(key.encode(), body, hashlib.sha256).hexdigest()


def report(event, actor="site", cap=None, cpu=None, **fields):
    """POST one dot to the monitor. Returns the decision dict, or None."""
    body = json.dumps(
        {"event": event, "actor": actor, "cap": cap, "cpu": cpu, "fields": fields},
        separators=(",", ":"),
        sort_keys=True,
    ).encode()
    req = urllib.request.Request(_URL + "/api/dot", data=body, method="POST")
    req.add_header("Content-Type", "application/json")
    if _TOKEN:
        req.add_header("X-DotDNA-Token", _TOKEN)
    if _ACTOR_TOKEN:
        req.add_header("X-DotDNA-Actor-Token", _ACTOR_TOKEN)
    if _SIGN and _ACTOR_TOKEN:
        req.add_header("X-DotDNA-Signature", _sign(body, _ACTOR_TOKEN))
    try:
        with urllib.request.urlopen(req, timeout=2) as r:
            return json.loads(r.read())
    except Exception as e:  # never let monitoring break the host program
        print(f"[report_dot] dot failed (event={event}): {e}", file=sys.stderr)
        return None


if __name__ == "__main__":
    actor = os.environ.get("DOTDNA_ACTOR", "sports")
    print(report("user.signup", actor=actor, cap="db", email_domain="example.com"))
