use anyhow::{Context, Result};
use regex_lite::Regex;

use crate::config::WindowRuleConfig;

#[derive(Debug, Clone)]
pub struct WindowMeta<'a> {
    pub app_id: &'a str,
    pub title: &'a str,
    pub is_xwayland: bool,
    pub is_floating: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuleEffects {
    pub float: Option<bool>,
    pub size: Option<(i32, i32)>,
    pub position: Option<(i32, i32)>,
    pub workspace: Option<u32>,
    pub no_focus: bool,
    pub suppress_maximize: bool,
}

#[derive(Debug, Clone)]
pub struct CompiledWindowRule {
    #[allow(dead_code)]
    pub name: String,
    match_class: Option<Regex>,
    match_title: Option<Regex>,
    match_xwayland: Option<bool>,
    match_float: Option<bool>,
    pub float: Option<bool>,
    pub size: Option<(i32, i32)>,
    pub position: Option<(i32, i32)>,
    pub workspace: Option<u32>,
    pub no_focus: bool,
    pub suppress_maximize: bool,
}

impl CompiledWindowRule {
    pub fn compile(name: String, cfg: &WindowRuleConfig) -> Result<Self> {
        let match_class = match &cfg.match_class {
            Some(pat) => Some(
                Regex::new(pat)
                    .with_context(|| format!("invalid match_class regex '{pat}' in rule '{name}'"))?,
            ),
            None => None,
        };
        let match_title = match &cfg.match_title {
            Some(pat) => Some(
                Regex::new(pat)
                    .with_context(|| format!("invalid match_title regex '{pat}' in rule '{name}'"))?,
            ),
            None => None,
        };

        Ok(Self {
            name,
            match_class,
            match_title,
            match_xwayland: cfg.match_xwayland,
            match_float: cfg.match_float,
            float: cfg.float,
            size: cfg.size.map(|[w, h]| (w.max(1), h.max(1))),
            position: cfg.position.map(|[x, y]| (x, y)),
            workspace: cfg.workspace.filter(|w| (1..=10).contains(w)),
            no_focus: cfg.no_focus,
            suppress_maximize: cfg.suppress_maximize,
        })
    }

    pub fn matches(&self, meta: &WindowMeta<'_>) -> bool {
        if let Some(re) = &self.match_class {
            if !re.is_match(meta.app_id) {
                return false;
            }
        }
        if let Some(re) = &self.match_title {
            if !re.is_match(meta.title) {
                return false;
            }
        }
        if let Some(xw) = self.match_xwayland {
            if meta.is_xwayland != xw {
                return false;
            }
        }
        if let Some(fl) = self.match_float {
            if meta.is_floating != fl {
                return false;
            }
        }
        true
    }
}

pub fn evaluate_rules(rules: &[CompiledWindowRule], meta: &WindowMeta<'_>) -> RuleEffects {
    let mut effects = RuleEffects::default();
    for rule in rules {
        if rule.matches(meta) {
            if let Some(f) = rule.float {
                effects.float = Some(f);
            }
            if let Some(s) = rule.size {
                effects.size = Some(s);
            }
            if let Some(p) = rule.position {
                effects.position = Some(p);
            }
            if let Some(w) = rule.workspace {
                effects.workspace = Some(w);
            }
            if rule.no_focus {
                effects.no_focus = true;
            }
            if rule.suppress_maximize {
                effects.suppress_maximize = true;
            }
        }
    }
    effects
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_class_and_applies_float_size() {
        let cfg = WindowRuleConfig {
            match_class: Some("^org\\.pulseaudio\\.pavucontrol$".into()),
            float: Some(true),
            size: Some([900, 600]),
            ..Default::default()
        };
        let rule = CompiledWindowRule::compile("pavu".into(), &cfg).unwrap();

        let matched = evaluate_rules(
            std::slice::from_ref(&rule),
            &WindowMeta {
                app_id: "org.pulseaudio.pavucontrol",
                title: "Volume Control",
                is_xwayland: false,
                is_floating: false,
            },
        );
        assert_eq!(matched.float, Some(true));
        assert_eq!(matched.size, Some((900, 600)));

        let missed = evaluate_rules(
            &[rule],
            &WindowMeta {
                app_id: "foot",
                title: "foot",
                is_xwayland: false,
                is_floating: false,
            },
        );
        assert_eq!(missed.float, None);
    }
}
