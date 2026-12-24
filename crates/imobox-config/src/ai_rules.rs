use std::collections::BTreeSet;
use std::path::Path;

use serde::Deserialize;

/// Built-in default AI Agent optimization rule set for Google Gemini & Antigravity IDE.
/// Embedded directly into the binary so it works out of the box with zero external file
/// dependencies, while also supporting user overrides via
/// `<rule_set_dir>/ai-agent-gemini-antigravity.json`.
pub const EMBEDDED_AI_RULES_JSON: &str =
    include_str!("../../../rules/ai-agent-gemini-antigravity.json");

pub const AI_RULES_FILENAME: &str = "ai-agent-gemini-antigravity.json";

#[derive(Debug, Clone)]
pub struct AiAgentRuleSet {
    pub domains: Vec<String>,
    pub domain_suffixes: Vec<String>,
    pub reject_quic_udp_443: bool,
}

#[derive(Debug, Deserialize)]
struct RawAiRulesFile {
    #[serde(default)]
    optimizations: RawOptimizations,
    #[serde(default)]
    groups: std::collections::BTreeMap<String, RawRuleGroup>,
}

#[derive(Debug, Deserialize, Default)]
struct RawOptimizations {
    #[serde(default = "default_true")]
    reject_quic_udp_443_for_ai_domains: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize, Default)]
struct RawRuleGroup {
    #[serde(default)]
    domains: Vec<String>,
    #[serde(default)]
    domain_suffixes: Vec<String>,
}

impl AiAgentRuleSet {
    /// Loads the embedded Gemini & Antigravity rule set and optionally merges any
    /// user-customized `<rule_set_dir>/ai-agent-gemini-antigravity.json` file.
    pub fn load(rule_set_dir: Option<&Path>) -> Self {
        let mut domains = BTreeSet::new();
        let mut suffixes = BTreeSet::new();
        let mut reject_quic = true;

        if let Ok(parsed) = serde_json::from_str::<RawAiRulesFile>(EMBEDDED_AI_RULES_JSON) {
            reject_quic = parsed.optimizations.reject_quic_udp_443_for_ai_domains;
            merge_groups(&parsed, &mut domains, &mut suffixes);
        }

        if let Some(dir) = rule_set_dir {
            let override_path = dir.join(AI_RULES_FILENAME);
            if let Ok(raw) = std::fs::read_to_string(&override_path) {
                if let Ok(parsed) = serde_json::from_str::<RawAiRulesFile>(&raw) {
                    reject_quic = parsed.optimizations.reject_quic_udp_443_for_ai_domains;
                    merge_groups(&parsed, &mut domains, &mut suffixes);
                }
            }
        }

        Self {
            domains: domains.into_iter().collect(),
            domain_suffixes: suffixes.into_iter().collect(),
            reject_quic_udp_443: reject_quic,
        }
    }

    /// Formats domains & suffixes for Xray routing/DNS (`full:` for exact, `domain:` for suffix).
    pub fn to_xray_domains(&self) -> Vec<String> {
        let mut out = Vec::with_capacity(self.domains.len() + self.domain_suffixes.len());
        let mut seen = BTreeSet::new();
        for s in &self.domain_suffixes {
            let clean = s.trim().trim_start_matches('.').to_lowercase();
            if !clean.is_empty() && seen.insert(format!("domain:{clean}")) {
                out.push(format!("domain:{clean}"));
            }
        }
        for d in &self.domains {
            let clean = d.trim().trim_start_matches('.').to_lowercase();
            if !clean.is_empty()
                && !seen.contains(&format!("domain:{clean}"))
                && seen.insert(format!("full:{clean}"))
            {
                out.push(format!("full:{clean}"));
            }
        }
        out
    }

    /// Formats suffixes with leading `.` for sing-box `domain_suffix` rules.
    pub fn to_singbox_suffixes(&self) -> Vec<String> {
        self.domain_suffixes
            .iter()
            .filter_map(|s| {
                let clean = s.trim().trim_start_matches('.').to_lowercase();
                (!clean.is_empty()).then(|| format!(".{clean}"))
            })
            .collect()
    }
}

fn merge_groups(
    parsed: &RawAiRulesFile,
    domains: &mut BTreeSet<String>,
    suffixes: &mut BTreeSet<String>,
) {
    for grp in parsed.groups.values() {
        for d in &grp.domains {
            let clean = d.trim().trim_start_matches('.').to_lowercase();
            if !clean.is_empty() {
                domains.insert(clean);
            }
        }
        for s in &grp.domain_suffixes {
            let clean = s.trim().trim_start_matches('.').to_lowercase();
            if !clean.is_empty() {
                suffixes.insert(clean);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_ai_rules_parse_cleanly() {
        let rs = AiAgentRuleSet::load(None);
        assert!(rs.domains.iter().any(|d| d == "gemini.google.com"));
        assert!(rs.domains.iter().any(|d| d == "cloudcode-pa.googleapis.com"));
        assert!(rs.domains.iter().any(|d| d == "antigravity.google"));
        assert!(rs.domains.iter().any(|d| d == "robinfrontend-pa.googleapis.com"));
        assert!(rs.reject_quic_udp_443);
        assert!(!rs.to_xray_domains().is_empty());
        assert!(!rs.to_singbox_suffixes().is_empty());
    }
}
