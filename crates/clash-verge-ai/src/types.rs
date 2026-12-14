use crate::AiError;
use serde::{Deserialize, Serialize};
use serde_yaml_ng::Mapping;

/// Entirely local; intentionally not serializable.
pub struct Snapshot {
    pub profile_id: String,
    pub revision: String,
    pub config: Mapping,
}

/// The host rechecks both identity and revision under its write lock. A change
/// is successful only after persistence, validation and runtime activation.
pub trait Host: Send + Sync {
    fn snapshot(&self) -> impl Future<Output = Result<Snapshot, AiError>> + Send;
    fn apply_rules(
        &self,
        profile_id: &str,
        revision: &str,
        rules: &[String],
    ) -> impl Future<Output = Result<Applied, AiError>> + Send;
    fn rollback(
        &self,
        profile_id: &str,
        revision: &str,
        rollback_id: &str,
    ) -> impl Future<Output = Result<Reverted, AiError>> + Send;
}

#[derive(Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderConfig {
    pub provider_id: String,
    pub base_url: String,
    pub model: String,
    pub api_key: Option<String>,
}

#[derive(Clone, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct ProviderInfo {
    pub provider_id: String,
    pub model: String,
    pub origin: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_label: Option<String>,
}

#[derive(Default, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct PreviewRequest {}

#[derive(Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProposeRequest {
    pub profile_id: String,
    pub revision: String,
    pub instruction: String,
    #[serde(default)]
    pub include_endpoints: bool,
    pub provider_id: String,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ApplyRequest {
    pub proposal_id: String,
    pub profile_id: String,
    pub revision: String,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RollbackRequest {
    pub rollback_id: String,
    pub profile_id: String,
    pub revision: String,
}

#[derive(Serialize, PartialEq, Eq, Hash, Clone)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Node {
    pub protocol: String,
    pub host: String,
    pub port: u16,
}

#[derive(Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub profile_id: String,
    pub revision: String,
    pub targets: Vec<String>,
    pub nodes: Vec<Node>,
    pub rule_count: usize,
    pub providers: Vec<ProviderInfo>,
}

#[derive(Serialize, Deserialize, Copy, Clone)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum Kind {
    #[serde(rename = "DOMAIN")]
    Domain,
    #[serde(rename = "DOMAIN-SUFFIX")]
    DomainSuffix,
    #[serde(rename = "IP-CIDR")]
    IpCidr,
    #[serde(rename = "IP-CIDR6")]
    IpCidr6,
    #[serde(rename = "DST-PORT")]
    DstPort,
}

#[derive(Serialize, Deserialize, Clone)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub kind: Kind,
    pub value: String,
    pub target: String,
}

#[derive(Clone, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Diff {
    pub position: String,
    pub before_count: usize,
    pub after_count: usize,
    pub added: Vec<String>,
}

#[derive(Clone, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Proposal {
    pub proposal_id: String,
    pub profile_id: String,
    pub revision: String,
    pub summary: String,
    pub rules: Vec<Rule>,
    pub warnings: Vec<String>,
    pub diff: Diff,
}

#[derive(Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Applied {
    pub revision: String,
    pub rollback_id: String,
}

#[derive(Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Reverted {
    pub revision: String,
}
