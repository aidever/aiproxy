use crate::{AiError, Diff, Kind, Node, Preview, ProviderInfo, Rule, Snapshot};
use serde::Deserialize;
use serde_json::{Value as Json, json};
use serde_yaml_ng::Value;
use std::{
    collections::HashSet,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
};

pub(crate) fn sensitive(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    [
        "://",
        "subscription=",
        "token=",
        "token:",
        "token ",
        "token%3d",
        "access_token",
        "refresh_token",
        "://",
        "%3a%2f%2f",
        "oaiat-",
        "password",
        "passwd",
        "passwd:",
        "bearer ",
        "authorization:",
        "proxy-providers:",
        "proxies:",
        "proxy-groups:",
        "secret:",
        "sk-",
        "api_key",
        "api-key",
        "apikey",
        "private-key",
        "uuid:",
        "userpass",
        "client-secret",
        "://",
        "vmess:",
        "trojan:",
        "ss:",
    ]
    .iter()
    .any(|part| lower.contains(part))
        || s.contains('@')
        || s.split_whitespace()
            .any(|w| w.starts_with("eyJ") && w.split('.').count() == 3)
}

fn domain(s: &str) -> bool {
    s.len() <= 253
        && s.contains('.')
        && !s.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && s.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn node(value: &Value) -> Option<Node> {
    let proxy = value.as_mapping()?;
    let protocol = proxy.get("type")?.as_str()?;
    if !matches!(
        protocol,
        "ss" | "ssr"
            | "vmess"
            | "vless"
            | "trojan"
            | "hysteria"
            | "hysteria2"
            | "tuic"
            | "http"
            | "socks5"
            | "wireguard"
            | "snell"
            | "anytls"
    ) {
        return None;
    }
    let host = proxy.get("server")?.as_str()?;
    if sensitive(host) || !(host.parse::<IpAddr>().is_ok() || domain(host)) {
        return None;
    }
    let port = u16::try_from(proxy.get("port")?.as_u64()?).ok().filter(|n| *n > 0)?;
    Some(Node {
        protocol: protocol.to_owned(),
        host: host.to_owned(),
        port,
    })
}

fn safe_target(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s == s.trim()
        && !sensitive(s)
        && !s.contains([',', '(', ')', '#', '?', '=', '\\', '/', '<', '>'])
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
}

impl Snapshot {
    fn items(&self, key: &str) -> &[Value] {
        self.config
            .get(key)
            .and_then(Value::as_sequence)
            .map_or(&[], Vec::as_slice)
    }

    pub(crate) fn check(&self, profile: &str, revision: &str) -> Result<(), AiError> {
        if self.profile_id != profile || self.revision != revision {
            return Err(AiError::conflict());
        }
        if self.config.get("rules").is_some_and(|v| !v.is_sequence()) {
            return Err(AiError::unavailable());
        }
        Ok(())
    }

    pub(crate) fn view(&self, providers: Vec<ProviderInfo>) -> Preview {
        let mut targets = vec!["DIRECT".to_owned(), "REJECT".to_owned()];
        for group in self.items("proxy-groups") {
            if let Some(name) = group.get("name").and_then(Value::as_str)
                && safe_target(name)
                && !targets.iter().any(|target| target == name)
            {
                targets.push(name.to_owned());
                if targets.len() == 130 {
                    break;
                }
            }
        }
        let mut seen = HashSet::new();
        let nodes = self
            .items("proxies")
            .iter()
            .filter_map(node)
            .filter(|n| seen.insert(n.clone()))
            .take(128)
            .collect();
        Preview {
            profile_id: self.profile_id.clone(),
            revision: self.revision.clone(),
            providers,
            targets,
            nodes,
            rule_count: self.items("rules").len(),
        }
    }

    pub(crate) fn diff(&self, rules: &[Rule]) -> Result<Diff, AiError> {
        let existing = self.items("rules");
        let mut matchers = HashSet::new();
        let mut added = Vec::new();
        for rule in rules {
            let kind = serde_json::to_value(rule.kind).map_err(|_| AiError::proposal())?;
            let tag = kind.as_str().ok_or_else(AiError::proposal)?;
            let key = format!("{tag},{}", rule.value);
            if !matchers.insert(key.clone())
                || existing.iter().filter_map(Value::as_str).any(|old| {
                    let mut fields = old.split(',').map(str::trim);
                    fields.next().is_some_and(|s| s.eq_ignore_ascii_case(tag))
                        && fields.next().is_some_and(|s| s.eq_ignore_ascii_case(&rule.value))
                })
            {
                return Err(AiError::proposal());
            }
            added.push(format!("{key},{}", rule.target));
        }
        Ok(Diff {
            position: "prepend".to_owned(),
            before_count: existing.len(),
            after_count: existing.len() + added.len(),
            added,
        })
    }
}

impl Preview {
    pub(crate) fn input(&self, instruction: &str, send_nodes: bool) -> Result<Json, AiError> {
        let instruction = instruction.trim();
        if instruction.is_empty() || instruction.chars().count() > 2000 {
            return Err(AiError::invalid());
        }
        if sensitive(instruction) {
            return Err(AiError::sensitive());
        }
        let mut targets = vec!["DIRECT".to_owned(), "REJECT".to_owned()];
        let mut groups: Vec<_> = self.targets.iter().enumerate().skip(2).collect();
        groups.sort_by_key(|(_, name)| std::cmp::Reverse(name.len()));
        // Substitute once, never inside a hostname or a previously assigned alias.
        let mut text = String::new();
        let mut start = 0;
        let part = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
        for (at, ch) in instruction.char_indices() {
            if at < start {
                continue;
            }
            let rest = &instruction[at..];
            let mut replaced = false;
            for (i, name) in &groups {
                let bracketed = rest
                    .strip_prefix('[')
                    .and_then(|r| r.strip_prefix(name.as_str()))
                    .is_some_and(|r| r.starts_with(']'));
                let literal = rest.strip_prefix(name.as_str()).is_some_and(|r| {
                    !r.chars().next().is_some_and(part) && !instruction[..at].chars().next_back().is_some_and(part)
                });
                if !bracketed && !literal {
                    continue;
                }
                let alias = format!("GROUP_{i}");
                text.push_str(&alias);
                if !targets.contains(&alias) {
                    targets.push(alias);
                }
                start = at + name.len() + 2 * usize::from(bracketed);
                replaced = true;
                break;
            }
            if !replaced {
                text.push(ch);
            }
        }
        if sensitive(&text) {
            return Err(AiError::sensitive());
        }
        let mut input = json!({"instruction":text, "targets":targets, "ruleCount": self.rule_count});
        if send_nodes {
            input["nodes"] = json!(self.nodes);
        }
        Ok(input)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Plan {
    pub(crate) summary: String,
    pub(crate) rules: Vec<Rule>,
}

fn network(s: &str, v6: bool) -> Option<String> {
    let (address, width) = s.split_once('/')?;
    let bits = width.parse::<u8>().ok()?;
    if v6 {
        let ip = address.parse::<Ipv6Addr>().ok()?;
        ((1..=128).contains(&bits) && ip.to_bits() & (u128::MAX >> (bits - 1) >> 1) == 0)
            .then(|| format!("{ip}/{bits}"))
    } else {
        let ip = address.parse::<Ipv4Addr>().ok()?;
        ((1..=32).contains(&bits) && ip.to_bits() & (u32::MAX >> (bits - 1) >> 1) == 0).then(|| format!("{ip}/{bits}"))
    }
}

impl Plan {
    pub(crate) fn parse(raw: &str, view: &Preview, input: &Json) -> Result<Self, AiError> {
        let mut plan: Self = serde_json::from_str(raw).map_err(|_| AiError::proposal())?;
        if !(1..=16).contains(&plan.rules.len())
            || plan.summary.len() > 1500
            || sensitive(&plan.summary)
            || plan.summary.chars().any(|c| c.is_control() && !c.is_whitespace())
        {
            return Err(AiError::proposal());
        }
        let allowed = input["targets"].as_array().ok_or_else(AiError::proposal)?;
        for rule in &mut plan.rules {
            if !allowed.iter().any(|name| name.as_str() == Some(&rule.target)) {
                return Err(AiError::proposal());
            }
            if let Some(index) = rule.target.strip_prefix("GROUP_").and_then(|s| s.parse::<usize>().ok()) {
                rule.target = view.targets.get(index).ok_or_else(AiError::proposal)?.clone();
            }
            let v = &rule.value;
            rule.value = match rule.kind {
                Kind::Domain | Kind::DomainSuffix if domain(v) && !sensitive(v) => Some(v.to_ascii_lowercase()),
                Kind::IpCidr => network(v, false),
                Kind::IpCidr6 => network(v, true),
                Kind::DstPort if v.bytes().all(|b| b.is_ascii_digit()) => {
                    v.parse::<u16>().ok().filter(|p| *p > 0).map(|p| p.to_string())
                }
                _ => None,
            }
            .ok_or_else(AiError::proposal)?;
        }
        Ok(plan)
    }
}
