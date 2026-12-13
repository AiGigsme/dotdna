//! Startup configuration (`dotdna.json`): budgets, loop guard, global
//! control gates, and extra rules — everything a public operator needs to
//! configure the fence *without writing code*. Loaded by `serve`/`watch`
//! from `$DOTDNA_CONFIG` or `./dotdna.json` (if present), applied after
//! seeding and before chain replay, so operator actions recorded in the
//! ledger (dashboard toggles, locks) win over file defaults on restart.

use std::collections::HashMap;

use serde::Deserialize;

use crate::{dot::Control, fence::Fence, policy::Rule};

#[derive(Clone, Debug, Default, Deserialize)]
pub struct LoopGuardConfig {
    pub n: usize,
    #[serde(default = "default_loop_seconds")]
    pub seconds: f64,
}

fn default_loop_seconds() -> f64 {
    10.0
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Config {
    /// Per-actor budget caps in USD (reserve-then-settle enforced).
    #[serde(default)]
    pub budgets: HashMap<String, f64>,
    #[serde(default)]
    pub default_budget: Option<f64>,
    #[serde(default)]
    pub loop_guard: Option<LoopGuardConfig>,
    /// Global control gates: {"skip": true, "tap": false, ...}
    /// (Python names tap/bittoss accepted).
    #[serde(default)]
    pub global_enabled: HashMap<String, bool>,
    /// Extra rules appended/replaced by name-or-scope at startup.
    #[serde(default)]
    pub rules: Vec<Rule>,
}

impl Config {
    pub fn parse(s: &str) -> Result<Self, String> {
        serde_json::from_str(s).map_err(|e| format!("invalid dotdna config: {e}"))
    }

    /// Load if present; a missing file is Ok(None) (seeded defaults apply).
    pub fn load(path: &str) -> Result<Option<Self>, String> {
        if !std::path::Path::new(path).exists() {
            return Ok(None);
        }
        let text =
            std::fs::read_to_string(path).map_err(|e| format!("cannot read config {path}: {e}"))?;
        Ok(Some(Self::parse(&text)?))
    }

    /// Apply to a fence directly (no dots emitted for config application;
    /// the ledger records *changes*, config is the operator's file).
    /// Order: budgets/loop, then rules (set_rule enables its control),
    /// then explicit globals (file wins over rule-implied enables).
    pub fn apply(&self, fence: &Fence) {
        {
            let meters_arc = fence.meters();
            let mut m = meters_arc.lock().unwrap();
            for (actor, usd) in &self.budgets {
                m.set_budget(actor, *usd);
            }
            if let Some(b) = self.default_budget {
                m.set_default_budget(b);
            }
            if let Some(lg) = &self.loop_guard {
                m.set_loop_guard(lg.n, lg.seconds);
            }
        }
        for rule in &self.rules {
            fence.policy().lock().unwrap().set_rule(rule.clone());
        }
        for (name, on) in &self.global_enabled {
            if let Ok(control) = Control::parse(name) {
                fence.policy().lock().unwrap().set_global(control, *on);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::MemStore;

    #[test]
    fn config_parses_and_applies_budgets_rules_globals() {
        let cfg = Config::parse(
            r#"{
              "budgets": {"c0fi": 5.0},
              "default_budget": 2.0,
              "loop_guard": {"n": 20, "seconds": 10},
              "global_enabled": {"skip": true, "tap": false},
              "rules": [{"name":"no-net","control":"skip","enabled":true,
                         "event":"agent.net","cap":"network"}]
            }"#,
        )
        .unwrap();
        let fence = Fence::seeded(Box::new(MemStore::new()));
        cfg.apply(&fence);
        assert_eq!(fence.meters().lock().unwrap().cap_for("c0fi"), Some(5.0));
        assert_eq!(fence.meters().lock().unwrap().cap_for("other"), Some(2.0));
        {
            let policy_arc = fence.policy();
            let pol = policy_arc.lock().unwrap();
            assert!(pol.global_on(Control::Skip));
            assert!(!pol.global_on(Control::TapDump));
            assert!(pol.rules.iter().any(|r| r.name == "no-net"));
        } // guard dropped here: fence.dot() below re-locks the same mutex
        // enforcement actually bites
        let d = fence.dot("agent.net", "anyone", Some("network"), None);
        assert!(!d.allowed, "config skip rule + global on must block");
    }

    #[test]
    fn invalid_config_is_an_error_not_a_silent_default() {
        assert!(Config::parse("{not json").is_err());
        assert!(Config::parse(r#"{"budgets": {"x": "lots"}}"#).is_err());
        assert!(Config::load("/nonexistent/dotdna.json").unwrap().is_none());
    }
}
