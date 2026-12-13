//! Stdlib HTTP server: the Replit-compatible contract, hardened (blueprint
//! §5.5, B7/B8). One thread per connection; no async runtime, no TLS here
//! (platform terminates it). Auth is header-only, never `?t=` in a URL.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::Arc,
    time::Duration,
};

use serde_json::{Map, Value, json};

use crate::{
    dot::{Control, TraceContext},
    fence::Fence,
    policy::Rule,
};

pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub token: String,
    /// Per-actor tokens (B7): actor -> required X-DotDNA-Actor-Token.
    /// Additive over the shared token: configured actors must present
    /// their own; unconfigured actors fall back to the shared token
    /// unless `require_actor_tokens` is set.
    pub actor_tokens: std::collections::HashMap<String, String>,
    pub require_actor_tokens: bool,
    /// Require a valid HMAC-SHA256 signature (X-DotDNA-Signature over the
    /// raw body, keyed by the actor's token) on /api/dot when set. When
    /// unset, signatures are still verified if presented.
    pub require_signed: bool,
}

const MAX_BODY: usize = 64 * 1024;
const CONTAINMENT_HTML: &str = include_str!("../containment_map.html");

fn is_loopback_host(host: &str) -> bool {
    host == "127.0.0.1" || host == "::1" || host == "localhost"
}

fn token_eq(expected: &str, provided: Option<&str>) -> bool {
    match provided {
        Some(p) => {
            // Constant-time-ish compare to avoid trivial timing leaks.
            let (a, b) = (p.as_bytes(), expected.as_bytes());
            let mut diff = (a.len() ^ b.len()) as u8;
            for i in 0..a.len().max(b.len()) {
                diff |= a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0);
            }
            diff == 0
        }
        None => false,
    }
}

/// HMAC-SHA256 (RFC 2104) built on the sha2 crate already in the tree —
/// no new dependency for signed dots (blueprint M3).
pub fn hmac_sha256_hex(key: &[u8], msg: &[u8]) -> String {
    use sha2::{Digest as _, Sha256};
    const BLOCK: usize = 64;
    let mut k = if key.len() > BLOCK {
        Sha256::digest(key).to_vec()
    } else {
        key.to_vec()
    };
    k.resize(BLOCK, 0);
    let ipad: Vec<u8> = k.iter().map(|b| b ^ 0x36).collect();
    let opad: Vec<u8> = k.iter().map(|b| b ^ 0x5c).collect();
    let mut inner = Sha256::new();
    inner.update(&ipad);
    inner.update(msg);
    let inner_hash = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(&opad);
    outer.update(inner_hash);
    outer
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn token_ok(cfg: &ServerConfig, provided: Option<&str>) -> bool {
    if cfg.token.is_empty() {
        return is_loopback_host(&cfg.host);
    }
    token_eq(&cfg.token, provided)
}

/// Python-dialect names, additive only (Rust fields stay in responses).
fn py_action(rust: &str) -> &'static str {
    match rust {
        "pass" => "pass",
        "pass_armed" => "pass(armed)",
        "skip" | "locked" | "inhibit" | "bit_tossed" => "blocked",
        "shunted" => "shunted",
        "faked" => "faked",
        "tapped" => "tapped",
        _ => "pass",
    }
}
fn py_control(rust: &str) -> &'static str {
    match rust {
        "tap_dump" => "tap",
        "bit_toss" => "bittoss",
        _ => match rust {
            "pass" => "pass",
            "skip" => "skip",
            "lock" => "lock",
            "inhibit" => "inhibit",
            "shunt" => "shunt",
            "plausibility" => "plausibility",
            _ => "pass",
        },
    }
}

fn respond(stream: &mut TcpStream, status: u16, ctype: &str, body: &str) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        413 => "Payload Too Large",
        _ => "Error",
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

fn json_response(stream: &mut TcpStream, status: u16, value: &Value) {
    respond(stream, status, "application/json", &value.to_string());
}

const DASHBOARD: &str = r#"<!doctype html><meta charset=utf-8><title>DotDNA</title>
<style>body{background:#070a10;color:#e6ecf4;font-family:ui-monospace,monospace;margin:20px}
table{border-collapse:collapse;font-size:12px}td,th{border:1px solid #1a2331;padding:3px 8px}
a{color:#4fd1a1}.bad{color:#ff5468}.ok{color:#4fd1a1}button{cursor:pointer}
.sw{padding:2px 10px;border:1px solid #26303f;background:#101826;color:#8a97a8;border-radius:10px}
.sw.on{background:#0c211a;color:#4fd1a1;border-color:#1c5a44}</style>
<h1>DotDNA <span style="color:#4fd1a1">fence</span></h1>
<p>dots: <b id=n>…</b> · chain: <b id=v>…</b> · <a href="/containment">containment map</a></p>
<label>token (header-only, page memory only — never in URL): <input id=t type=password></label>
<button id=refresh>refresh</button> <span id=err style="color:#f2b64a"></span>
<h3>controls (off = armed)</h3><div id=controls></div>
<h3>frozen actors</h3><div id=locks></div>
<p><input id=lockActor placeholder="actor to lock"> <button id=lockBtn>lock actor</button></p>
<h3>spend by actor (USD)</h3><div id=spends></div>
<table id=d></table>
<script>
const TK=()=>document.getElementById('t').value;
async function api(p,b){const r=await fetch(p,{method:b?'POST':'GET',headers:{'X-DotDNA-Token':TK(),'Content-Type':'application/json'},body:b?JSON.stringify(b):undefined});return r.json()}
async function refresh(){let s=await api('/api/state');if(s.error){let e=document.getElementById('err');e.textContent='Enter your DotDNA token above, then Refresh.';let t=document.getElementById('t');t.focus();t.select();return}document.getElementById('err').textContent='';
document.getElementById('n').textContent=s.total;document.getElementById('v').textContent=s.chain_ok?'ok':'BROKEN';
const pol=s.policy||{enabled:{}};
document.getElementById('controls').innerHTML=Object.keys(pol.enabled||{}).map(c=>'<button class="sw '+(pol.enabled[c]?'on':'')+'" data-c="'+c+'">'+c+': '+(pol.enabled[c]?'ON':'armed')+'</button> ').join('');
document.querySelectorAll('.sw').forEach(b=>b.onclick=async()=>{let now=!b.classList.contains('on');await api('/api/control',{name:b.dataset.c,on:now});refresh()});
document.getElementById('locks').innerHTML=(pol.locks||[]).map(a=>a+' <button data-a="'+a+'">release</button>').join('<br>')||'none';
document.querySelectorAll('#locks button').forEach(b=>b.onclick=async()=>{await api('/api/unlock',{actor:b.dataset.a});refresh()});
let rows=(s.recent||[]).slice().reverse();
document.getElementById('d').innerHTML='<tr><th>seq</th><th>event</th><th>actor</th><th>decision</th></tr>'+rows.map(d=>'<tr><td>'+d.seq+'</td><td>'+d.event+'</td><td>'+d.actor+'</td><td class="'+((d.action||'')==='pass'||(d.action||'')==='pass(armed)'?'ok':'bad')+'">'+(d.action||'')+'</td></tr>').join('')}
document.getElementById('spends').innerHTML=((s.spends||[]).map(x=>x[0]+': $'+Number(x[1]).toFixed(2)).join('<br>')||'none');
document.getElementById('refresh').onclick=refresh;
document.getElementById('lockBtn').onclick=async()=>{let a=document.getElementById('lockActor').value.trim();if(a){await api('/api/lock',{actor:a});refresh()}};
refresh();
let streamTimer=null;
async function streamListen(){try{const r=await fetch('/stream',{headers:{'X-DotDNA-Token':TK()}});if(!r.ok)return;const reader=r.body.getReader();const dec=new TextDecoder();let buf='';for(;;){const {done,value}=await reader.read();if(done)break;buf+=dec.decode(value,{stream:true});let i;while((i=buf.indexOf('\n\n'))>=0){buf=buf.slice(i+2);if(!streamTimer)streamTimer=setTimeout(()=>{streamTimer=null;refresh()},300);}}}catch(e){}}
streamListen();
</script>"#;

fn handle(mut stream: TcpStream, fence: Arc<Fence>, cfg: Arc<ServerConfig>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let mut first = String::new();
    if reader.read_line(&mut first).is_err() {
        return;
    }
    let parts: Vec<&str> = first.split_whitespace().collect();
    if parts.len() < 2 {
        json_response(&mut stream, 400, &json!({"error": "bad request line"}));
        return;
    }
    let (method, raw_path) = (parts[0], parts[1]);
    let path = raw_path.split('?').next().unwrap_or(raw_path);

    let mut content_length: usize = 0;
    let mut token_hdr: Option<String> = None;
    let mut actor_token_hdr: Option<String> = None;
    let mut sig_hdr: Option<String> = None;
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            match k.trim().to_ascii_lowercase().as_str() {
                "content-length" => content_length = v.trim().parse().unwrap_or(0),
                "x-dotdna-token" => token_hdr = Some(v.trim().to_owned()),
                "x-dotdna-actor-token" => actor_token_hdr = Some(v.trim().to_owned()),
                "x-dotdna-signature" => sig_hdr = Some(v.trim().to_owned()),
                "authorization" => {
                    if let Some(t) = v.trim().strip_prefix("Bearer ") {
                        token_hdr = Some(t.to_owned());
                    }
                }
                _ => {}
            }
        }
    }
    if content_length > MAX_BODY {
        json_response(&mut stream, 413, &json!({"error": "body too large"}));
        return;
    }
    let mut body = vec![0u8; content_length];
    if reader.read_exact(&mut body).is_err() {
        json_response(&mut stream, 400, &json!({"error": "short body"}));
        return;
    }
    let body_text = String::from_utf8_lossy(&body).into_owned();
    let authed = token_ok(&cfg, token_hdr.as_deref());

    match (method, path) {
        ("GET", "/") => respond(&mut stream, 200, "text/html; charset=utf-8", DASHBOARD),
        ("GET", "/containment") => respond(
            &mut stream,
            200,
            "text/html; charset=utf-8",
            CONTAINMENT_HTML,
        ),
        ("GET", "/stream") => {
            if !authed {
                json_response(&mut stream, 401, &json!({"error": "token required"}));
                return;
            }
            let rx = fence.subscribe();
            let policy = fence.policy().lock().unwrap().python_state();
            if write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\n\r\n").is_err() {
                return;
            }
            let _ = write!(
                stream,
                "data: {}\n\n",
                json!({"type": "policy", "policy": policy})
            );
            let _ = stream.flush();
            loop {
                match rx.recv_timeout(Duration::from_secs(15)) {
                    Ok(msg) => {
                        if write!(stream, "data: {msg}\n\n").is_err() || stream.flush().is_err() {
                            break;
                        }
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                        if write!(stream, ": ping\n\n").is_err() || stream.flush().is_err() {
                            break;
                        }
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        }
        ("GET", "/favicon.ico") => respond(
            &mut stream,
            200,
            "image/svg+xml",
            "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 100 100'><circle cx='50' cy='50' r='38' fill='#4fd1a1'/></svg>",
        ),
        ("GET", "/api/health") => json_response(
            &mut stream,
            200,
            &json!({"ok": true, "dots": fence.store_len(), "chain_ok": fence.verify().is_ok()}),
        ),
        ("GET", "/api/state") => {
            if !authed {
                json_response(&mut stream, 401, &json!({"error": "token required"}));
                return;
            }
            let (generation, locks, inhibits, rules) = {
                let policy_arc = fence.policy();
                let p = policy_arc.lock().unwrap();
                (
                    p.generation,
                    p.locks.iter().cloned().collect::<Vec<_>>(),
                    p.inhibits.iter().cloned().collect::<Vec<_>>(),
                    p.rules.len(),
                )
            };
            let all = fence.recent(usize::MAX);
            let mut agg: Map<String, Value> = Map::new();
            for d in &all {
                let act = d
                    .fields
                    .get("decision_action")
                    .and_then(Value::as_str)
                    .unwrap_or("pass");
                let entry = agg.entry(d.event.clone()).or_insert_with(|| json!({}));
                if let Some(obj) = entry.as_object_mut() {
                    let slot = obj.entry(act.to_owned()).or_insert_with(|| json!(0));
                    *slot = json!(slot.as_i64().unwrap_or(0) + 1);
                }
            }
            let recent: Vec<Value> = all
                .iter()
                .rev()
                .take(50)
                .map(|d| {
                    let mut v = serde_json::to_value(d).unwrap_or(Value::Null);
                    if let Some(obj) = v.as_object_mut() {
                        let act = d
                            .fields
                            .get("decision_action")
                            .and_then(Value::as_str)
                            .unwrap_or("pass");
                        let ctrl = d
                            .fields
                            .get("decision_control")
                            .and_then(Value::as_str)
                            .unwrap_or("pass");
                        obj.insert("id".into(), json!(d.hash));
                        obj.insert("trace".into(), json!(d.trace_id));
                        obj.insert("ts".into(), json!(d.ts_ms));
                        obj.insert("control".into(), json!(py_control(ctrl)));
                        obj.insert("action".into(), json!(py_action(act)));
                    }
                    v
                })
                .collect();
            let policy_state = fence.policy().lock().unwrap().python_state();
            json_response(
                &mut stream,
                200,
                &json!({
                    "policy_generation": generation,
                    "locks": locks,
                    "inhibits": inhibits,
                    "rules": rules,
                    "dots": fence.store_len(),
                    "total": fence.store_len(),
                    "taps": fence.tap_len(),
                    "agg": agg,
                    "policy": policy_state,
                    "spends": fence.spend_snapshot(),
                    "chain_ok": fence.verify().is_ok(),
                    "recent": recent,
                }),
            );
        }
        ("POST", "/api/dot") => {
            if !authed {
                json_response(&mut stream, 401, &json!({"error": "token required"}));
                return;
            }
            let req: Value = match serde_json::from_str(&body_text) {
                Ok(v) => v,
                Err(e) => {
                    json_response(&mut stream, 400, &json!({"error": e.to_string()}));
                    return;
                }
            };
            let get = |k: &str| req.get(k).and_then(Value::as_str).unwrap_or("");
            let actor_name = if get("actor").is_empty() {
                "site"
            } else {
                get("actor")
            };
            if let Some(expected) = cfg.actor_tokens.get(actor_name) {
                if !token_eq(expected, actor_token_hdr.as_deref()) {
                    json_response(
                        &mut stream,
                        403,
                        &json!({"error": "actor token required for this actor"}),
                    );
                    return;
                }
            } else if cfg.require_actor_tokens {
                json_response(
                    &mut stream,
                    403,
                    &json!({"error": "unknown actor (actor tokens required)"}),
                );
                return;
            }
            // Signed dots (M3): signature over the raw body, keyed by the
            // actor's token. Required when require_signed; verified
            // whenever presented. A valid signature also satisfies the
            // per-actor bearer requirement above only if that already
            // passed — signing narrows, never widens, access.
            let signature = sig_hdr.as_deref();
            if cfg.require_signed || signature.is_some() {
                let key = cfg.actor_tokens.get(actor_name);
                match (key, signature) {
                    (Some(k), Some(s))
                        if token_eq(
                            &hmac_sha256_hex(k.as_bytes(), body_text.as_bytes()),
                            Some(s),
                        ) => {}
                    _ => {
                        json_response(
                            &mut stream,
                            403,
                            &json!({"error": "valid X-DotDNA-Signature required"}),
                        );
                        return;
                    }
                }
            }
            let ctx = match req.get("trace_id").and_then(Value::as_str) {
                Some(t) if !t.is_empty() => TraceContext::continuing(t),
                _ => TraceContext::mint(),
            };
            let fields = req
                .get("fields")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            let decision = fence.dot_ctx(
                &ctx,
                get("event"),
                actor_name,
                req.get("cap").and_then(Value::as_str),
                req.get("cpu").and_then(Value::as_str),
                fields,
            );
            let mut out = serde_json::to_value(&decision).unwrap();
            if let Some(obj) = out.as_object_mut() {
                let rust_action = decision.action.as_str().to_owned();
                obj.insert("rust_action".into(), json!(rust_action));
                obj.insert("action".into(), json!(decision.python_action()));
                obj.insert("trace".into(), json!(decision.trace_id));
                obj.insert(
                    "control".into(),
                    json!(py_control(decision.control.as_str())),
                );
            }
            json_response(&mut stream, 200, &out);
        }
        ("POST", "/api/control") => {
            if !authed {
                json_response(&mut stream, 401, &json!({"error": "token required"}));
                return;
            }
            let req: Value = match serde_json::from_str(&body_text) {
                Ok(v) => v,
                Err(e) => {
                    json_response(&mut stream, 400, &json!({"error": e.to_string()}));
                    return;
                }
            };
            // Python dashboard shape {name, on, params} toggles the global
            // gate; Rust shape {control, enabled, scopes...} sets a rule.
            if let Some(name) = req.get("name").and_then(Value::as_str) {
                match Control::parse(name) {
                    Ok(control) => {
                        let on = req.get("on").and_then(Value::as_bool).unwrap_or(true);
                        fence.set_global(control, on);
                        if let Some(params) = req.get("params") {
                            let bp = params
                                .get("bittoss")
                                .and_then(|b| b.get("p"))
                                .and_then(Value::as_f64);
                            let to = params
                                .get("shunt")
                                .and_then(|s| s.get("to"))
                                .and_then(Value::as_str);
                            fence.set_params(bp, to);
                        }
                        let st = fence.policy().lock().unwrap().python_state();
                        json_response(&mut stream, 200, &json!({"ok": true, "state": st}));
                    }
                    Err(e) => {
                        json_response(&mut stream, 400, &json!({"error": e}));
                    }
                }
                return;
            }
            let control_name = req.get("control").and_then(Value::as_str).unwrap_or("pass");
            match Control::parse(control_name) {
                Ok(control) => {
                    let mut rule = Rule::new(control);
                    rule.enabled = req.get("enabled").and_then(Value::as_bool).unwrap_or(true);
                    rule.actor = req.get("actor").and_then(Value::as_str).map(str::to_owned);
                    rule.event = req.get("event").and_then(Value::as_str).map(str::to_owned);
                    rule.cap = req.get("cap").and_then(Value::as_str).map(str::to_owned);
                    rule.cpu = req.get("cpu").and_then(Value::as_str).map(str::to_owned);
                    rule.p = req.get("p").and_then(Value::as_f64).unwrap_or(0.5);
                    rule.shunt_to = req
                        .get("shunt_to")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    rule.fake_result = req.get("fake_result").cloned();
                    fence.set_rule(rule);
                    let st = fence.policy().lock().unwrap().python_state();
                    json_response(&mut stream, 200, &json!({"ok": true, "state": st}));
                }
                Err(e) => json_response(&mut stream, 400, &json!({"error": e})),
            }
        }
        ("POST", "/api/lock") | ("POST", "/api/unlock") => {
            if !authed {
                json_response(&mut stream, 401, &json!({"error": "token required"}));
                return;
            }
            let req: Value = serde_json::from_str(&body_text).unwrap_or(Value::Object(Map::new()));
            let lock = path == "/api/lock";
            if let Some(actor) = req.get("actor").and_then(Value::as_str) {
                if lock {
                    fence.lock_actor(actor);
                } else {
                    fence.unlock_actor(actor);
                }
            } else if let Some(cap) = req.get("cap").and_then(Value::as_str) {
                if lock {
                    fence.inhibit_cap(cap);
                } else {
                    fence.uninhibit_cap(cap);
                }
            } else {
                json_response(&mut stream, 400, &json!({"error": "actor or cap required"}));
                return;
            }
            json_response(&mut stream, 200, &json!({"ok": true}));
        }
        _ => json_response(&mut stream, 404, &json!({"error": "not found"})),
    }
}

/// Bind and serve forever. Fails closed: a non-loopback bind with no token is
/// refused outright (blueprint B4/B8).
pub fn serve(fence: Arc<Fence>, cfg: ServerConfig) -> Result<(), String> {
    if !is_loopback_host(&cfg.host) && cfg.token.is_empty() {
        return Err(format!(
            "refusing to bind {} without DOTDNA_TOKEN (fail-closed; set a long random token)",
            cfg.host
        ));
    }
    let listener = TcpListener::bind((cfg.host.as_str(), cfg.port))
        .map_err(|e| format!("bind {}:{} failed: {e}", cfg.host, cfg.port))?;
    eprintln!(
        "dotdna listening on http://{}:{}  (dashboard /, map /containment)",
        cfg.host, cfg.port
    );
    let cfg = Arc::new(cfg);
    for stream in listener.incoming() {
        match stream {
            Ok(s) => {
                let (f, c) = (fence.clone(), (*cfg).clone_cfg());
                std::thread::spawn(move || handle(s, f, c));
            }
            Err(e) => eprintln!("accept error: {e}"),
        }
    }
    Ok(())
}

impl ServerConfig {
    fn clone_cfg(&self) -> Arc<Self> {
        Arc::new(ServerConfig {
            host: self.host.clone(),
            port: self.port,
            token: self.token.clone(),
            actor_tokens: self.actor_tokens.clone(),
            require_actor_tokens: self.require_actor_tokens,
            require_signed: self.require_signed,
        })
    }
}

pub fn parse_actor_tokens(spec: &str) -> std::collections::HashMap<String, String> {
    spec.split(',')
        .filter_map(|pair| pair.split_once(':'))
        .map(|(a, tok)| (a.trim().to_owned(), tok.trim().to_owned()))
        .filter(|(a, tok)| !a.is_empty() && !tok.is_empty())
        .collect()
}

/// Bind (ephemeral when port=0) and serve on a background thread.
/// Used by the demo/manager program; returns the bound port.
pub fn spawn_server(
    fence: Arc<Fence>,
    cfg: ServerConfig,
) -> Result<(u16, std::thread::JoinHandle<()>), String> {
    if !is_loopback_host(&cfg.host) && cfg.port == 0 && cfg.token.is_empty() {
        return Err("refusing ephemeral non-loopback spawn without token".into());
    }
    let listener = TcpListener::bind((cfg.host.as_str(), cfg.port))
        .map_err(|e| format!("bind {}:{} failed: {e}", cfg.host, cfg.port))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let cfg = Arc::new(cfg);
    let join = std::thread::spawn(move || {
        for s in listener.incoming().flatten() {
            let (f, c) = (fence.clone(), (*cfg).clone_cfg());
            std::thread::spawn(move || handle(s, f, c));
        }
    });
    Ok((port, join))
}

pub fn config_from_env() -> ServerConfig {
    ServerConfig {
        host: std::env::var("DOTDNA_HOST").unwrap_or_else(|_| "127.0.0.1".into()),
        port: std::env::var("DOTDNA_PORT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(8787),
        token: std::env::var("DOTDNA_TOKEN").unwrap_or_default(),
        actor_tokens: parse_actor_tokens(&std::env::var("DOTDNA_ACTOR_TOKENS").unwrap_or_default()),
        require_actor_tokens: std::env::var("DOTDNA_REQUIRE_ACTOR_TOKENS").as_deref() == Ok("1"),
        require_signed: std::env::var("DOTDNA_REQUIRE_SIGNED").as_deref() == Ok("1"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::MemStore;

    fn roundtrip(port: u16, request: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(request.as_bytes()).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn token_guards_mutations_and_dot_round_trips() {
        let fence = Arc::new(Fence::new(Box::new(MemStore::new())));
        let cfg = ServerConfig {
            host: "127.0.0.1".into(),
            port: 0,
            token: "sekrit".into(),
            actor_tokens: Default::default(),
            require_actor_tokens: false,
            require_signed: false,
        };
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let cfg_arc = Arc::new(cfg);
        std::thread::spawn(move || {
            for s in listener.incoming().flatten() {
                let (f, c) = (fence.clone(), cfg_arc.clone());
                std::thread::spawn(move || handle(s, f, c));
            }
        });
        std::thread::sleep(Duration::from_millis(50));

        let unauth = roundtrip(
            port,
            "POST /api/dot HTTP/1.1\r\nHost: x\r\nContent-Length: 22\r\n\r\n{\"event\":\"user.signup\"}",
        );
        assert!(
            unauth.contains("401"),
            "unauthenticated dot must 401: {unauth}"
        );

        let body = "{\"event\":\"user.signup\",\"actor\":\"humormeai\",\"cap\":\"db\"}";
        let auth = roundtrip(
            port,
            &format!(
                "POST /api/dot HTTP/1.1\r\nHost: x\r\nX-DotDNA-Token: sekrit\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            ),
        );
        assert!(auth.contains("200"), "tokened dot must 200: {auth}");
        assert!(auth.contains("\"allowed\":true"), "{auth}");
    }

    fn spawn_test_server(fence: Arc<Fence>, cfg: ServerConfig) -> u16 {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let cfg_arc = Arc::new(cfg);
        std::thread::spawn(move || {
            for s in listener.incoming().flatten() {
                let (f, c) = (fence.clone(), cfg_arc.clone());
                std::thread::spawn(move || handle(s, f, c));
            }
        });
        std::thread::sleep(Duration::from_millis(30));
        port
    }

    fn post(port: u16, path: &str, token: &str, extra_hdr: &str, body: &str) -> String {
        roundtrip(
            port,
            &format!(
                "POST {path} HTTP/1.1\r\nHost: x\r\nX-DotDNA-Token: {token}\r\n{extra_hdr}Content-Length: {}\r\n\r\n{body}",
                body.len()
            ),
        )
    }

    #[test]
    fn python_control_shape_and_seeded_armed_flow() {
        let fence = Arc::new(Fence::seeded(Box::new(MemStore::new())));
        let cfg = ServerConfig {
            host: "127.0.0.1".into(),
            port: 0,
            token: "sekrit".into(),
            actor_tokens: Default::default(),
            require_actor_tokens: false,
            require_signed: false,
        };
        let port = spawn_test_server(fence, cfg);
        // Seeded skip rule, global off -> pass(armed), Python action dialect.
        let r = post(
            port,
            "/api/dot",
            "sekrit",
            "",
            "{\"event\":\"agent.net\",\"actor\":\"a\",\"cap\":\"network\"}",
        );
        assert!(r.contains("\"action\":\"pass(armed)\""), "{r}");
        assert!(r.contains("\"control\":\"skip\""), "{r}");
        // Python dashboard toggle shape {name, on}.
        let r = post(
            port,
            "/api/control",
            "sekrit",
            "",
            "{\"name\":\"skip\",\"on\":true}",
        );
        assert!(r.contains("\"ok\":true"), "{r}");
        assert!(r.contains("\"skip\":true"), "{r}");
        // Now the seeded rule bites.
        let r = post(
            port,
            "/api/dot",
            "sekrit",
            "",
            "{\"event\":\"agent.net\",\"actor\":\"a\",\"cap\":\"network\"}",
        );
        assert!(r.contains("\"action\":\"blocked\""), "{r}");
        assert!(r.contains("\"allowed\":false"), "{r}");
        // /api/state carries Python policy shape alongside Rust keys.
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(b"GET /api/state HTTP/1.1\r\nHost: x\r\nX-DotDNA-Token: sekrit\r\n\r\n")
            .unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        assert!(out.contains("\"policy\""), "{out}");
        assert!(out.contains("\"agg\""), "{out}");
        assert!(
            out.contains("\"total\":3"),
            "2 agent dots + 1 dotted policy.control: {out}"
        );
    }

    #[test]
    fn per_actor_token_required_when_configured() {
        let fence = Arc::new(Fence::new(Box::new(MemStore::new())));
        let mut tokens = std::collections::HashMap::new();
        tokens.insert("humormeai".to_owned(), "actor-secret".to_owned());
        let cfg = ServerConfig {
            host: "127.0.0.1".into(),
            port: 0,
            token: "sekrit".into(),
            actor_tokens: tokens,
            require_actor_tokens: false,
            require_signed: false,
        };
        let port = spawn_test_server(fence, cfg);
        let body = "{\"event\":\"user.signup\",\"actor\":\"humormeai\"}";
        let r = post(port, "/api/dot", "sekrit", "", body);
        assert!(
            r.contains("403"),
            "shared token alone must not impersonate configured actor: {r}"
        );
        let r = post(
            port,
            "/api/dot",
            "sekrit",
            "X-DotDNA-Actor-Token: actor-secret\r\n",
            body,
        );
        assert!(r.contains("200"), "{r}");
        // Unconfigured actor still works with the shared token.
        let r = post(
            port,
            "/api/dot",
            "sekrit",
            "",
            "{\"event\":\"x\",\"actor\":\"other\"}",
        );
        assert!(r.contains("200"), "{r}");
    }

    #[test]
    fn hmac_matches_rfc4231_case1() {
        let key = [0x0bu8; 20];
        assert_eq!(
            hmac_sha256_hex(&key, b"Hi There"),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
    }

    #[test]
    fn signed_dot_required_and_verified() {
        let fence = Arc::new(Fence::new(Box::new(MemStore::new())));
        let mut tokens = std::collections::HashMap::new();
        tokens.insert("sports".to_owned(), "sign-key".to_owned());
        let cfg = ServerConfig {
            host: "127.0.0.1".into(),
            port: 0,
            token: "sekrit".into(),
            actor_tokens: tokens,
            require_actor_tokens: false,
            require_signed: true,
        };
        let port = spawn_test_server(fence, cfg);
        let body = "{\"event\":\"user.signup\",\"actor\":\"sports\"}";
        // bearer correct, signature missing -> 403
        let r = post(
            port,
            "/api/dot",
            "sekrit",
            "X-DotDNA-Actor-Token: sign-key\r\n",
            body,
        );
        assert!(r.contains("403"), "{r}");
        // wrong signature -> 403
        let r = post(
            port,
            "/api/dot",
            "sekrit",
            "X-DotDNA-Actor-Token: sign-key\r\nX-DotDNA-Signature: deadbeef\r\n",
            body,
        );
        assert!(r.contains("403"), "{r}");
        // valid signature over raw body -> 200
        let sig = hmac_sha256_hex(b"sign-key", body.as_bytes());
        let r = post(
            port,
            "/api/dot",
            "sekrit",
            &format!("X-DotDNA-Actor-Token: sign-key\r\nX-DotDNA-Signature: {sig}\r\n"),
            body,
        );
        assert!(r.contains("200"), "{r}");
    }

    #[test]
    fn favicon_served_not_404() {
        let fence = Arc::new(Fence::new(Box::new(MemStore::new())));
        let cfg = ServerConfig {
            host: "127.0.0.1".into(),
            port: 0,
            token: String::new(),
            actor_tokens: Default::default(),
            require_actor_tokens: false,
            require_signed: false,
        };
        let port = spawn_test_server(fence, cfg);
        let r = roundtrip(port, "GET /favicon.ico HTTP/1.1\r\nHost: x\r\n\r\n");
        assert!(r.contains("200") && r.contains("image/svg+xml"), "{r}");
    }

    #[test]
    fn stream_sends_initial_policy_event() {
        let fence = Arc::new(Fence::new(Box::new(MemStore::new())));
        let cfg = ServerConfig {
            host: "127.0.0.1".into(),
            port: 0,
            token: "sekrit".into(),
            actor_tokens: Default::default(),
            require_actor_tokens: false,
            require_signed: false,
        };
        let port = spawn_test_server(fence, cfg);
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s.write_all(b"GET /stream HTTP/1.1\r\nHost: x\r\nX-DotDNA-Token: sekrit\r\n\r\n")
            .unwrap();
        let mut text = String::new();
        let mut buf = [0u8; 4096];
        for _ in 0..10 {
            let n = s
                .read(&mut buf)
                .expect("stream must send initial policy event");
            text.push_str(&String::from_utf8_lossy(&buf[..n]));
            if text.contains("\"policy\"") {
                break;
            }
        }
        assert!(text.contains("text/event-stream"), "{text}");
        assert!(text.contains("\"policy\""), "{text}");
    }

    #[test]
    fn parse_actor_tokens_spec() {
        let m = parse_actor_tokens("a:tok1, b:tok2 ,,:x,c:");
        assert_eq!(m.len(), 2);
        assert_eq!(m.get("a").unwrap(), "tok1");
    }

    #[test]
    fn non_loopback_without_token_refuses() {
        let fence = Arc::new(Fence::new(Box::new(MemStore::new())));
        let cfg = ServerConfig {
            host: "0.0.0.0".into(),
            port: 0,
            token: String::new(),
            actor_tokens: Default::default(),
            require_actor_tokens: false,
            require_signed: false,
        };
        assert!(serve(fence, cfg).is_err());
    }
}
