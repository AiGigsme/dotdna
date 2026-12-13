//! External supervision (next-step M2, standalone model): tail a JSONL
//! action log written by *any* other program (e.g. an agent runner's
//! `runs.jsonl`), turn each line into a dot, and enforce budgets / loop
//! guards from outside it. The watched program's code is never touched;
//! stopping it, when a cap trips, is an operator-supplied shell command
//! (e.g. killing its pidfile) executed by the `dotdna watch` command.

use std::process::Command;

use serde_json::{Map, Value, json};

use crate::{
    dot::{TraceContext, now_ms},
    fence::Fence,
};

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedLine {
    pub event: String,
    pub actor: String,
    pub cap: Option<String>,
    pub cost: f64,
    pub fields: Map<String, Value>,
}

/// Map one JSONL line onto (event, actor, cap, cost, fields). Key spellings
/// cover the shapes agent runners commonly log; anything unparseable or
/// non-object is skipped by the caller.
pub fn parse_line(line: &str, default_actor: &str) -> Option<ParsedLine> {
    let v: Value = serde_json::from_str(line).ok()?;
    let obj = v.as_object()?;
    let pick = |keys: &[&str]| {
        keys.iter()
            .find_map(|k| obj.get(*k).and_then(Value::as_str))
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let event =
        pick(&["event", "type", "action", "name"]).unwrap_or_else(|| "external.line".into());
    let actor =
        pick(&["actor", "bot", "agent", "actor_id"]).unwrap_or_else(|| default_actor.to_owned());
    let cap = pick(&["cap", "capability", "kind"]);
    let cost = ["cost_usd", "cost", "usd", "price"]
        .iter()
        .find_map(|k| obj.get(*k).and_then(Value::as_f64))
        .unwrap_or(0.0);
    Some(ParsedLine {
        event,
        actor,
        cap,
        cost,
        fields: obj.clone(),
    })
}

#[derive(Clone, Debug, PartialEq)]
pub enum WatchOutcome {
    Dotted { actor: String, event: String },
    Tripped { actor: String, detail: String },
    Skipped,
}

pub struct Watcher {
    pub default_actor: String,
    pub stop_cmd: Option<String>,
}

impl Default for Watcher {
    fn default() -> Self {
        Self {
            default_actor: "external".into(),
            stop_cmd: None,
        }
    }
}

impl Watcher {
    /// Process one log line against the fence. On a budget/loop trip the
    /// actor is locked, `on_trip` is invoked with the stop command (the
    /// caller decides whether to actually execute it, and only once), and
    /// the outcome reports the trip.
    pub fn process_line(
        &self,
        fence: &Fence,
        line: &str,
        on_trip: &mut impl FnMut(&str),
    ) -> WatchOutcome {
        let Some(parsed) = parse_line(line, &self.default_actor) else {
            return WatchOutcome::Skipped;
        };
        let trip =
            fence
                .meters()
                .lock()
                .unwrap()
                .record_attempt(&parsed.actor, &parsed.event, now_ms());
        if let Some(trip) = trip {
            fence.lock_actor(&parsed.actor);
            if let Some(cmd) = &self.stop_cmd {
                on_trip(cmd);
            }
            return WatchOutcome::Tripped {
                actor: parsed.actor,
                detail: trip.detail,
            };
        }
        let mut fields = parsed.fields.clone();
        if parsed.cost > 0.0 {
            fields.insert("cost_usd".into(), json!(parsed.cost));
        }
        let decision = fence.dot_ctx(
            &TraceContext::mint(),
            &parsed.event,
            &parsed.actor,
            parsed.cap.as_deref(),
            None,
            fields,
        );
        if decision.blocked() {
            if let Some(cmd) = &self.stop_cmd {
                on_trip(cmd);
            }
            return WatchOutcome::Tripped {
                actor: parsed.actor,
                detail: decision.label(),
            };
        }
        if parsed.cost > 0.0 {
            let trip = fence
                .meters()
                .lock()
                .unwrap()
                .settle(&parsed.actor, 0.0, parsed.cost);
            if let Some(trip) = trip {
                fence.lock_actor(&parsed.actor);
                if let Some(cmd) = &self.stop_cmd {
                    on_trip(cmd);
                }
                return WatchOutcome::Tripped {
                    actor: parsed.actor,
                    detail: trip.detail,
                };
            }
        }
        WatchOutcome::Dotted {
            actor: parsed.actor,
            event: parsed.event,
        }
    }
}

/// Execute the operator-supplied stop command via the platform shell:
/// `/bin/sh -c` on Unix, `cmd /C` on Windows.
pub fn run_stop_cmd(cmd: &str) -> Result<(), String> {
    #[cfg(windows)]
    let mut command = {
        let mut c = Command::new("cmd");
        c.arg("/C").arg(cmd);
        c
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut c = Command::new("/bin/sh");
        c.arg("-c").arg(cmd);
        c
    };
    let status = command
        .status()
        .map_err(|e| format!("stop cmd spawn failed: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("stop cmd exited {status}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::MemStore;

    #[test]
    fn parse_line_maps_common_spellings() {
        let p = parse_line(
            r#"{"type":"routine.run","bot":"music","cost_usd":1.5,"cap":"model"}"#,
            "external",
        )
        .unwrap();
        assert_eq!(p.event, "routine.run");
        assert_eq!(p.actor, "music");
        assert_eq!(p.cap.as_deref(), Some("model"));
        assert_eq!(p.cost, 1.5);
        let d = parse_line(r#"{"ok":true}"#, "fallback").unwrap();
        assert_eq!(
            (d.event.as_str(), d.actor.as_str()),
            ("external.line", "fallback")
        );
        assert!(parse_line("not json", "x").is_none());
        assert!(parse_line(r#"[1,2]"#, "x").is_none());
    }

    #[test]
    fn budget_trip_locks_and_invokes_stop_once() {
        let fence = Fence::new(Box::new(MemStore::new()));
        fence.meters().lock().unwrap().set_budget("music", 5.0);
        let w = Watcher {
            default_actor: "external".into(),
            stop_cmd: Some("kill 123".into()),
        };
        let mut stops = 0;
        let mut on_trip = |_cmd: &str| stops += 1;
        let first = w.process_line(
            &fence,
            r#"{"event":"run","actor":"music","cost_usd":3.0}"#,
            &mut on_trip,
        );
        assert!(
            matches!(first, WatchOutcome::Dotted { .. }),
            "first $3 line within $5 cap"
        );
        // Second settle brings spend to $6 > $5: budget trip, lock, stop hook.
        let second = w.process_line(
            &fence,
            r#"{"event":"run","actor":"music","cost_usd":3.0}"#,
            &mut on_trip,
        );
        assert!(
            matches!(second, WatchOutcome::Tripped { .. }),
            "2nd $3 line breaks $5 cap on settle"
        );
        assert!(fence.policy().lock().unwrap().locks.contains("music"));
        assert!(stops >= 1);
    }

    #[test]
    fn loop_trip_counts_watched_lines() {
        let fence = Fence::new(Box::new(MemStore::new()));
        fence.meters().lock().unwrap().set_loop_guard(2, 60.0);
        let w = Watcher::default();
        let mut noop = |_cmd: &str| {};
        let a = w.process_line(&fence, r#"{"event":"spin","actor":"a"}"#, &mut noop);
        let b = w.process_line(&fence, r#"{"event":"spin","actor":"a"}"#, &mut noop);
        assert!(matches!(a, WatchOutcome::Dotted { .. }));
        assert!(
            matches!(b, WatchOutcome::Tripped { .. }),
            "2nd identical line in window trips"
        );
    }
}
