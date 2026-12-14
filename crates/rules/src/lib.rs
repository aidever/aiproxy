//! Shared, shell-independent rule semantics. It owns no keys or network handles.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MatchKind {
    Domain,
    DomainSuffix,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RuleIntent {
    pub kind: MatchKind,
    pub domain: String,
    pub target: String,
}

impl RuleIntent {
    /// Resolves a typed proposal against local policy names, not arbitrary Mihomo syntax.
    pub fn validate(mut self, policies: &[String]) -> Result<Self, &'static str> {
        self.domain = self
            .domain
            .trim()
            .trim_end_matches('.')
            .to_ascii_lowercase();
        let labels: Vec<_> = self.domain.split('.').collect();
        if self.domain.len() > 253
            || labels.len() < 2
            || labels
                .last()
                .is_some_and(|label| !label.bytes().any(|b| b.is_ascii_alphabetic()))
            || labels.iter().any(|s| {
                s.is_empty()
                    || s.len() > 63
                    || s.starts_with('-')
                    || s.ends_with('-')
                    || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        {
            return Err("请输入完整域名，例如 example.com；国际化域名请用 Punycode。");
        }
        if !policies.contains(&self.target)
            || self.target.is_empty()
            || self.target.chars().any(|c| c == ',' || c.is_control())
        {
            return Err("所选出口不在可用列表中。");
        }
        Ok(self)
    }

    pub fn mihomo_rule(&self) -> String {
        let kind = match self.kind {
            MatchKind::Domain => "DOMAIN",
            MatchKind::DomainSuffix => "DOMAIN-SUFFIX",
        };
        format!("{kind},{},{}", self.domain, self.target)
    }

    /// Returns an index to prepend or replace an identical domain matcher.
    /// Refuses an order-sensitive conflict instead of silently changing an earlier match.
    pub fn edit_index(&self, existing: &[String]) -> Result<Option<usize>, &'static str> {
        let mut same = None;
        let mut broad = Vec::new();
        for (i, line) in existing.iter().enumerate() {
            let mut parts = line.split(',');
            let (Some(kind), Some(domain)) = (parts.next(), parts.next()) else {
                continue;
            };
            let domain = domain.trim().trim_end_matches('.').to_ascii_lowercase();
            let same_kind = matches!(
                (kind.trim(), self.kind),
                ("DOMAIN", MatchKind::Domain) | ("DOMAIN-SUFFIX", MatchKind::DomainSuffix)
            );
            if same_kind && domain == self.domain && same.replace(i).is_some() {
                return Err("配置已有重复匹配项，请先整理原规则。");
            }
            if (kind.trim() == "DOMAIN-SUFFIX"
                && self.kind == MatchKind::Domain
                && (domain == self.domain || suffix_of(&domain, &self.domain)))
                || (self.kind == MatchKind::DomainSuffix
                    && matches!(kind.trim(), "DOMAIN" | "DOMAIN-SUFFIX")
                    && (suffix_of(&self.domain, &domain)
                        || (kind.trim() == "DOMAIN" && domain == self.domain)))
            {
                broad.push(i);
            }
        }
        if broad.into_iter().any(|i| same.is_none_or(|j| i < j)) {
            return Err("和现有域名规则有顺序冲突，未生成改动。");
        }
        Ok(same)
    }
}

fn suffix_of(parent: &str, child: &str) -> bool {
    child
        .strip_suffix(parent)
        .is_some_and(|prefix| prefix.ends_with('.'))
}

/// A deliberately narrow offline language parser, not an AI model.
pub fn parse_local(text: &str) -> Result<RuleIntent, &'static str> {
    let text = text.trim();
    let (prefix, kind, ending) = if let Some(s) = text.strip_prefix("让 ") {
        (s, MatchKind::Domain, " 走 ")
    } else if let Some(s) = text.strip_prefix("让域名及子域名 ") {
        (s, MatchKind::DomainSuffix, " 走 ")
    } else {
        return Err(
            "离线模式请用「让 example.com 走 DIRECT」，或「让域名及子域名 example.com 走 DIRECT」。",
        );
    };
    let (domain, target) = prefix
        .split_once(ending)
        .ok_or("请写清要修改的域名和出口。")?;
    Ok(RuleIntent {
        kind,
        domain: domain.into(),
        target: target.trim().into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn intent(s: &str) -> Result<RuleIntent, &'static str> {
        parse_local(s)?.validate(&["DIRECT".into(), "工作".into()])
    }
    #[test]
    fn normalization_and_serialization() {
        let i = intent("让域名及子域名 ExAmPle.com. 走 工作").unwrap();
        assert_eq!(i.mihomo_rule(), "DOMAIN-SUFFIX,example.com,工作");
    }
    #[test]
    fn rejects_policy_and_syntax_injection() {
        for s in [
            "让 127.0.0.1 走 DIRECT",
            "让 x.com,DIRECT 走 DIRECT",
            "让 x.com 走 UNKNOWN",
            "让 x.com 走 DIRECT\nMATCH,REJECT",
        ] {
            assert!(intent(s).is_err(), "{s}");
        }
    }
    #[test]
    fn matcher_order_and_label_boundary() {
        let i = intent("让域名及子域名 example.com 走 DIRECT").unwrap();
        assert!(
            i.edit_index(&["DOMAIN,api.example.com,WORK".into()])
                .is_err()
        );
        assert_eq!(
            i.edit_index(&["DOMAIN,notexample.com,WORK".into()]),
            Ok(None)
        );
        let i = intent("让 EXAMPLE.com 走 DIRECT").unwrap();
        assert_eq!(
            i.edit_index(&["DOMAIN,example.com,WORK".into()]),
            Ok(Some(0))
        );
    }
}
