use super::{Config, profiles::PROFILE_WRITE_LOCK, runtime::IRuntime};
use crate::{
    core::{CoreManager, handle::Handle},
    utils::{dirs, help},
};
use clash_verge_ai::{AiError, Applied, Host, Reverted, Snapshot};
use clash_verge_config_render::SeqMap;
use nanoid::nanoid;
use serde_yaml_ng::{Mapping, Value};
use sha2::{Digest as _, Sha256};
use std::{
    path::PathBuf,
    sync::{Arc, LazyLock, Weak},
};

pub(crate) struct Desktop;

struct Current {
    snapshot: Snapshot,
    path: PathBuf,
    original: String,
}

// A switch away and back to identical content still invalidates earlier approvals.
// A weak reference also prevents address reuse while the generation is live.
static ACTIVATION: LazyLock<parking_lot::Mutex<(Weak<Box<IRuntime>>, String)>> =
    LazyLock::new(|| parking_lot::Mutex::new((Weak::new(), String::new())));

struct Undo {
    id: String,
    profile_id: String,
    revision: String,
    original: String,
    added: Vec<String>,
}

static UNDO: parking_lot::Mutex<Option<Undo>> = parking_lot::Mutex::new(None);

async fn current() -> Result<Current, AiError> {
    let profiles = Config::profiles().await.data_arc();
    let uid = profiles.current.as_deref().ok_or_else(AiError::unavailable)?;
    let active = profiles.get_item(uid).map_err(|_| AiError::unavailable())?;
    let rules_id = active.current_rules().ok_or_else(AiError::unavailable)?;
    let companion = profiles.get_item(rules_id).map_err(|_| AiError::unavailable())?;
    let file = companion.file.as_deref().ok_or_else(AiError::unavailable)?;
    // Only a profile's own rules companion is editable, never the subscription
    // body, a globally shared sheet, script, merge or arbitrary profile path.
    if companion.itype.as_deref() != Some("rules")
        || file != format!("{rules_id}.yaml")
        || !rules_id
            .as_str()
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        || profiles
            .items
            .iter()
            .flatten()
            .filter(|item| item.current_rules() == Some(rules_id))
            .count()
            != 1
        || profiles
            .items
            .iter()
            .flatten()
            .filter(|item| item.file.as_deref() == Some(file))
            .count()
            != 1
    {
        return Err(AiError::unavailable());
    }
    let path = dirs::app_profiles_dir().map_err(|_| AiError::unavailable())?.join(file);
    let meta = tokio::fs::symlink_metadata(&path)
        .await
        .map_err(|_| AiError::unavailable())?;
    if !meta.is_file() || meta.len() > 2 * 1024 * 1024 {
        return Err(AiError::unavailable());
    }
    let original = tokio::fs::read_to_string(&path)
        .await
        .map_err(|_| AiError::unavailable())?;
    let runtime = Config::runtime().await.data_arc();
    let config = runtime.config.clone().ok_or_else(AiError::unavailable)?;
    let epoch = {
        let mut generation = ACTIVATION.lock();
        let next = Arc::downgrade(&runtime);
        if !generation.0.ptr_eq(&next) {
            *generation = (next, nanoid!());
        }
        generation.1.clone()
    };
    let mut hash = Sha256::new();
    hash.update(epoch.as_bytes());
    hash.update(uid.as_bytes());
    hash.update(file.as_bytes());
    hash.update(original.as_bytes());
    let revision = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok(Current {
        snapshot: Snapshot {
            profile_id: uid.to_owned(),
            revision,
            config,
        },
        path,
        original,
    })
}

fn updated(current: &Current, added: &[String], undo: Option<String>) -> Result<(String, Mapping), AiError> {
    let mut expected = current.snapshot.config.clone();
    let rules = expected
        .get_mut("rules")
        .and_then(Value::as_sequence_mut)
        .ok_or_else(AiError::unavailable)?;
    let prefix: Vec<_> = added.iter().cloned().map(Value::String).collect();
    if let Some(old) = undo {
        if !rules.starts_with(&prefix) {
            return Err(AiError::conflict());
        }
        rules.drain(..prefix.len());
        return Ok((old, expected));
    }
    let mut companion: SeqMap = serde_yaml_ng::from_str(&current.original).map_err(|_| AiError::rejected())?;
    companion.prepend.splice(..0, prefix.iter().cloned());
    rules.splice(..0, prefix);
    let candidate = serde_yaml_ng::to_string(&companion).map_err(|_| AiError::rejected())?;
    Ok((candidate, expected))
}

async fn change(
    profile: &str,
    revision: &str,
    added: &[String],
    undo: Option<String>,
) -> Result<(String, String), AiError> {
    let write = Config::lock_config_write().await;
    let manager = CoreManager::global();
    let guard = manager.claim_config_update(&write).map_err(|_| AiError::conflict())?;
    let state = current().await?;
    if state.snapshot.profile_id != profile || state.snapshot.revision != revision {
        return Err(AiError::conflict());
    }
    let (candidate, expected) = updated(&state, added, undo)?;
    if candidate.len() > 2 * 1024 * 1024 {
        return Err(AiError::rejected());
    }
    help::save_yaml_str(&state.path, &candidate, None)
        .await
        .map_err(|_| AiError::rejected())?;
    if manager.apply_reviewed_rules(&guard, &expected).await.is_err() {
        help::save_yaml_str(&state.path, &state.original, None)
            .await
            .map_err(|_| AiError::unavailable())?;
        manager
            .apply_reviewed_rules(&guard, &state.snapshot.config)
            .await
            .map_err(|_| AiError::unavailable())?;
        return Err(AiError::rejected());
    }
    let after = current().await?;
    Handle::refresh_clash();
    Ok((after.snapshot.revision, state.original))
}

impl Host for Desktop {
    async fn snapshot(&self) -> Result<Snapshot, AiError> {
        let _profile = PROFILE_WRITE_LOCK.lock().await;
        Ok(current().await?.snapshot)
    }

    async fn apply_rules(&self, profile: &str, revision: &str, rules: &[String]) -> Result<Applied, AiError> {
        let _profile = PROFILE_WRITE_LOCK.lock().await;
        let (revision, original) = change(profile, revision, rules, None).await?;
        let rollback_id = nanoid!();
        *UNDO.lock() = Some(Undo {
            id: rollback_id.clone(),
            profile_id: profile.to_owned(),
            revision: revision.clone(),
            original,
            added: rules.to_vec(),
        });
        Ok(Applied { revision, rollback_id })
    }

    async fn rollback(&self, profile: &str, revision: &str, rollback_id: &str) -> Result<Reverted, AiError> {
        let _profile = PROFILE_WRITE_LOCK.lock().await;
        let (original, added) = {
            let saved = UNDO.lock();
            let entry = saved
                .as_ref()
                .filter(|e| e.profile_id == profile && e.revision == revision && e.id == rollback_id)
                .ok_or_else(AiError::conflict)?;
            (entry.original.clone(), entry.added.clone())
        };
        let (revision, _) = change(profile, revision, &added, Some(original)).await?;
        *UNDO.lock() = None;
        Ok(Reverted { revision })
    }
}
