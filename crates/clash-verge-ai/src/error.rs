use serde::Serialize;

#[derive(Debug, Clone, Serialize, thiserror::Error)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[error("{code}: {message}")]
pub struct AiError {
    pub code: String,
    pub message: String,
}

impl AiError {
    pub(crate) fn new(code: &str, message: &str) -> Self {
        Self {
            code: code.to_owned(),
            message: message.to_owned(),
        }
    }

    pub fn conflict() -> Self {
        Self::new(
            "conflict",
            "The proposal expired or the active profile changed. Refresh the preview.",
        )
    }

    pub fn invalid() -> Self {
        Self::new("invalid_request", "Check the instruction and provider settings.")
    }

    pub fn unavailable() -> Self {
        Self::new(
            "unavailable",
            "The active profile or runtime is unavailable. Check the current configuration.",
        )
    }

    pub fn rejected() -> Self {
        Self::new(
            "rejected",
            "The configuration change was not accepted. Check the active profile.",
        )
    }

    pub(crate) fn sensitive() -> Self {
        Self::new(
            "sensitive_input",
            "Remove credentials, URLs and pasted configuration before sending.",
        )
    }

    pub(crate) fn provider() -> Self {
        Self::new(
            "provider_unavailable",
            "Configure a provider locally before sending a request.",
        )
    }

    pub(crate) fn upstream() -> Self {
        Self::new(
            "upstream_failed",
            "The selected provider did not return a complete response.",
        )
    }

    pub(crate) fn proposal() -> Self {
        Self::new(
            "invalid_proposal",
            "The proposed rules are unsupported, unsafe or conflict with existing matchers.",
        )
    }
}
