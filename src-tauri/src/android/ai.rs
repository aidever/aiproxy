use clash_verge_ai::{
    AiError, Applied, ApplyRequest, Engine, Host, Preview, PreviewRequest, Proposal, ProposeRequest, ProviderConfig,
    ProviderInfo, Reverted, RollbackRequest, Snapshot,
};
use serde::Deserialize;
use serde_json::json;
use serde_yaml_ng::Value;
use sha2::{Digest as _, Sha256};
use tauri::{State, Wry, plugin::PluginHandle};
use tokio::sync::Mutex;

pub(super) struct AndroidAi {
    native: PluginHandle<Wry>,
    engine: Engine,
    write: Mutex<()>,
    undo: Mutex<Option<Undo>>,
}

struct Undo {
    ticket: String,
    profile: String,
    revision: String,
    overlay: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ActiveProfile {
    profile_id: String,
    epoch: String,
    source_digest: String,
    review_generation: String,
    source: String,
    overlay: Vec<String>,
}

impl ActiveProfile {
    fn revision(&self) -> String {
        let mut sha = Sha256::new();
        for part in [
            &self.profile_id,
            &self.epoch,
            &self.source_digest,
            &self.review_generation,
        ] {
            sha.update(part.len().to_le_bytes());
            sha.update(part.as_bytes());
        }
        for line in &self.overlay {
            sha.update(line.len().to_le_bytes());
            sha.update(line.as_bytes());
        }
        sha.finalize().iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn check(&self, profile: &str, revision: &str) -> Result<(), AiError> {
        if self.profile_id == profile && self.revision() == revision {
            Ok(())
        } else {
            Err(AiError::conflict())
        }
    }

    fn snapshot(&self) -> Result<Snapshot, AiError> {
        let mut config: serde_yaml_ng::Mapping =
            serde_yaml_ng::from_str(&self.source).map_err(|_| AiError::unavailable())?;
        let rules = config
            .get_mut("rules")
            .and_then(Value::as_sequence_mut)
            .ok_or_else(AiError::unavailable)?;
        rules.splice(..0, self.overlay.iter().cloned().map(Value::String));
        Ok(Snapshot {
            profile_id: self.profile_id.clone(),
            revision: self.revision(),
            config,
        })
    }
}

impl AndroidAi {
    pub(super) fn new(native: PluginHandle<Wry>) -> Self {
        Self {
            native,
            engine: Engine::default(),
            write: Mutex::new(()),
            undo: Mutex::new(None),
        }
    }

    async fn current(&self) -> Result<ActiveProfile, AiError> {
        self.native
            .run_mobile_plugin_async("reviewState", ())
            .await
            .map_err(|_| AiError::unavailable())
    }

    async fn publish(&self, before: &ActiveProfile, next: &[String]) -> Result<String, AiError> {
        if next.len() > 128 || next.iter().any(|line| line.len() > 512) {
            return Err(AiError::rejected());
        }
        let after: ActiveProfile = self
            .native
            .run_mobile_plugin_async(
                "publishReview",
                json!({
                    "profileId": before.profile_id,
                    "epoch": before.epoch,
                    "sourceDigest": before.source_digest,
                    "reviewGeneration": before.review_generation,
                    "expected": before.overlay,
                    "next": next,
                }),
            )
            .await
            .map_err(|error| {
                let code = error.to_string();
                if code.contains("conflict") {
                    AiError::conflict()
                } else if code.contains("runtime_recovery_failed") {
                    AiError {
                        code: "runtime_recovery_failed".into(),
                        message: "Recovery was not confirmed. Check your active rules before trying again.".into(),
                    }
                } else {
                    AiError::rejected()
                }
            })?;
        if after.profile_id != before.profile_id
            || after.epoch != before.epoch
            || after.source_digest != before.source_digest
            || after.review_generation == before.review_generation
            || after.overlay != next
        {
            return Err(AiError::conflict());
        }
        Ok(after.revision())
    }
}

impl Host for AndroidAi {
    async fn snapshot(&self) -> Result<Snapshot, AiError> {
        self.current().await?.snapshot()
    }

    async fn apply_rules(&self, profile: &str, revision: &str, rules: &[String]) -> Result<Applied, AiError> {
        let _write = self.write.lock().await;
        let before = self.current().await?;
        before.check(profile, revision)?;
        let next = [rules, before.overlay.as_slice()].concat();
        let mut nonce = [0u8; 24];
        getrandom::fill(&mut nonce).map_err(|_| AiError::unavailable())?;
        let ticket: String = nonce.iter().map(|byte| format!("{byte:02x}")).collect();
        let revision = self.publish(&before, &next).await?;
        *self.undo.lock().await = Some(Undo {
            ticket: ticket.clone(),
            profile: profile.to_owned(),
            revision: revision.clone(),
            overlay: before.overlay,
        });
        Ok(Applied {
            revision,
            rollback_id: ticket,
        })
    }

    async fn rollback(&self, profile: &str, revision: &str, rollback_id: &str) -> Result<Reverted, AiError> {
        let _write = self.write.lock().await;
        let before = self.current().await?;
        before.check(profile, revision)?;
        let overlay = {
            let saved = self.undo.lock().await;
            saved
                .as_ref()
                .filter(|undo| undo.profile == profile && undo.revision == revision && undo.ticket == rollback_id)
                .ok_or_else(AiError::conflict)?
                .overlay
                .clone()
        };
        let revision = self.publish(&before, &overlay).await?;
        *self.undo.lock().await = None;
        Ok(Reverted { revision })
    }
}

#[tauri::command]
pub(super) async fn ai_preview(state: State<'_, AndroidAi>, request: PreviewRequest) -> Result<Preview, AiError> {
    state.engine.preview(state.inner(), request).await
}

#[tauri::command]
pub(super) async fn ai_propose(state: State<'_, AndroidAi>, request: ProposeRequest) -> Result<Proposal, AiError> {
    state.engine.propose(state.inner(), request).await
}

#[tauri::command]
pub(super) async fn ai_apply(state: State<'_, AndroidAi>, request: ApplyRequest) -> Result<Applied, AiError> {
    state.engine.apply(state.inner(), request).await
}

#[tauri::command]
pub(super) async fn ai_rollback(state: State<'_, AndroidAi>, request: RollbackRequest) -> Result<Reverted, AiError> {
    state.engine.rollback(state.inner(), request).await
}

#[tauri::command]
pub(super) fn ai_configure_provider(
    state: State<'_, AndroidAi>,
    request: ProviderConfig,
) -> Result<ProviderInfo, AiError> {
    if request.provider_id.eq_ignore_ascii_case("chatgpt") {
        return Err(AiError::invalid());
    }
    state.engine.configure_provider(request)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_rule_content_after_undo_cannot_resurrect_revision() {
        let mut before = ActiveProfile {
            profile_id: "fixture".into(),
            epoch: "active-vpn".into(),
            source_digest: "original-profile".into(),
            review_generation: "first-generation".into(),
            source: "rules: ['MATCH,DIRECT']".into(),
            overlay: Vec::new(),
        };
        let first = before.revision();
        before.review_generation = "after-apply".into();
        before.overlay.push("DST-PORT,18444,REJECT".into());
        assert_ne!(before.revision(), first);
        before.review_generation = "after-undo".into();
        before.overlay.clear();
        assert!(before.check("fixture", &first).is_err());
    }
}
