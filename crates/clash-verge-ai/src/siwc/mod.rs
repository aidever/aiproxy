//! Local desktop SIWC only. No access token can be bound to a custom origin.
//! https://developers.openai.com/siwc/token-sharing-open-source/sign-in
mod auth;
use crate::{
    AiError, Engine, ProviderInfo,
    provider::{Completion, Provider, body, client, completed, read_limited},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    sync::{Arc, atomic::Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

const ID: &str = "chatgpt";

pub trait OpenLocal: Send + Sync {
    fn open_browser(&self, url: &str) -> Result<(), AiError>;
    fn lock(&self) -> Result<std::fs::File, AiError>;
    fn load(&self) -> Result<Option<String>, AiError>;
    fn save(&self, record: &str) -> Result<(), AiError>;
}

#[derive(Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct AccountView {
    pub account_id: String,
    pub label: String,
    pub connected: bool,
}
#[derive(Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub slug: String,
    pub display_name: String,
}
#[derive(Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub struct Catalog {
    pub account_id: String,
    pub label: String,
    pub models: Vec<Model>,
    pub first_use: bool,
}

#[derive(Serialize, Deserialize)]
struct Credentials {
    access_token: String,
    refresh_token: String,
    id_token: String,
    scope: String,
    expires: u64,
}
#[derive(Serialize, Deserialize)]
struct Account {
    account_id: String,
    label: String,
    subject: String,
    client_id: String,
    credentials: Option<Credentials>,
}
#[derive(Serialize, Deserialize)]
struct Registry {
    host_id: String,
    accounts: Vec<Account>,
}

fn invalid() -> AiError {
    AiError::new(
        "oauth_invalid",
        "This ChatGPT authorization could not be verified. Sign in again.",
    )
}
fn now() -> Result<u64, AiError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .map_err(|_| invalid())
}
fn new_host() -> Result<String, AiError> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| AiError::unavailable())?;
    bytes[6] = (bytes[6] & 15) | 64;
    bytes[8] = (bytes[8] & 63) | 128;
    let s: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    Ok(format!(
        "urn:uuid:{}-{}-{}-{}-{}",
        &s[..8],
        &s[8..12],
        &s[12..16],
        &s[16..20],
        &s[20..]
    ))
}

pub struct SignIn {
    local: Arc<dyn OpenLocal>,
}
impl SignIn {
    pub fn new(local: impl OpenLocal + 'static) -> Self {
        Self { local: Arc::new(local) }
    }
    fn load(&self) -> Result<Registry, AiError> {
        if let Some(data) = self.local.load()? {
            return serde_json::from_str(&data).map_err(|_| invalid());
        }
        let state = Registry {
            host_id: new_host()?,
            accounts: Vec::new(),
        };
        self.save(&state)?;
        Ok(state)
    }
    fn save(&self, state: &Registry) -> Result<(), AiError> {
        self.local.save(&serde_json::to_string(state).map_err(|_| invalid())?)
    }
    pub fn accounts(&self) -> Result<Vec<AccountView>, AiError> {
        let _lock = self.local.lock()?;
        let Some(data) = self.local.load()? else {
            return Ok(Vec::new());
        };
        let state: Registry = serde_json::from_str(&data).map_err(|_| invalid())?;
        Ok(state
            .accounts
            .into_iter()
            .map(|a| AccountView {
                account_id: a.account_id,
                label: a.label,
                connected: a.credentials.is_some(),
            })
            .collect())
    }
    pub async fn connect(&self, id: Option<&str>) -> Result<Catalog, AiError> {
        let lock = self.local.lock()?;
        let mut state = self.load()?;
        let old = id
            .map(|id| state.accounts.iter().find(|a| a.account_id == id).ok_or_else(invalid))
            .transpose()?;
        let account = auth::connect(self.local.as_ref(), &state.host_id, old).await?;
        let first_use = state.accounts.is_empty();
        let id = account.account_id.clone();
        if let Some(item) = state.accounts.iter_mut().find(|a| a.account_id == id) {
            *item = account;
        } else {
            if state.accounts.iter().any(|a| a.client_id == account.client_id) {
                return Err(invalid());
            }
            state.accounts.push(account);
        }
        self.save(&state)?;
        drop(lock);
        let mut catalog = self.models(&id).await?;
        catalog.first_use = first_use;
        Ok(catalog)
    }
    async fn access(&self, id: &str) -> Result<(String, String), AiError> {
        let _lock = self.local.lock()?;
        let mut state = self.load()?;
        let slot = state
            .accounts
            .iter()
            .position(|a| a.account_id == id)
            .ok_or_else(invalid)?;
        let a = &mut state.accounts[slot];
        if a.credentials.as_ref().ok_or_else(invalid)?.expires <= now()?.saturating_add(90) {
            a.credentials = Some(auth::refresh(a).await?);
            self.save(&state)?;
        }
        let saved = &state.accounts[slot];
        Ok((
            saved.credentials.as_ref().ok_or_else(invalid)?.access_token.clone(),
            saved.label.clone(),
        ))
    }
    pub async fn models(&self, id: &str) -> Result<Catalog, AiError> {
        let (token, label) = self.access(id).await?;
        let response = client()?
            .get("https://api.openai.com/v1/models")
            .bearer_auth(token)
            .send()
            .await
            .map_err(|_| AiError::upstream())?;
        let data: Value = serde_json::from_slice(&read_limited(response).await?).map_err(|_| AiError::upstream())?;
        let models: Vec<Model> = data["models"]
            .as_array()
            .ok_or_else(AiError::upstream)?
            .iter()
            .filter(|v| v["visibility"] == "list")
            .filter_map(|v| {
                let slug = v["slug"].as_str().filter(|s| !s.is_empty())?;
                let name = v["display_name"].as_str().filter(|s| !s.is_empty()).unwrap_or(slug);
                Some(Model {
                    slug: slug.to_owned(),
                    display_name: name.to_owned(),
                })
            })
            .collect();
        if models.is_empty() {
            return Err(AiError::new("oauth_unavailable", "No eligible models were listed."));
        }
        Ok(Catalog {
            account_id: id.to_owned(),
            label,
            models,
            first_use: false,
        })
    }
    pub async fn select(self: &Arc<Self>, engine: &Engine, id: &str, model: &str) -> Result<ProviderInfo, AiError> {
        // Never allow a slow model lookup to restore a signed-out registration.
        let version = engine.generation.load(Ordering::SeqCst);
        let catalog = self.models(id).await?;
        if !catalog.models.iter().any(|m| m.slug == model) {
            return Err(AiError::invalid());
        }
        let info = ProviderInfo {
            provider_id: ID.to_owned(),
            model: model.to_owned(),
            origin: "https://api.openai.com".to_owned(),
            account_label: Some(catalog.label),
        };
        let provider = LocalProvider {
            runtime: Arc::clone(self),
            id: id.to_owned(),
            info: info.clone(),
        };
        let mut providers = engine.providers.lock().map_err(|_| AiError::unavailable())?;
        if engine.generation.load(Ordering::SeqCst) != version {
            return Err(AiError::conflict());
        }
        providers.insert(ID.to_owned(), Arc::new(provider));
        engine.invalidate_reviews();
        drop(providers);
        Ok(info)
    }
    pub async fn disconnect(&self, engine: &Engine, id: &str) -> Result<(), AiError> {
        let _lock = self.local.lock()?;
        let mut state = self.load()?;
        let account = state
            .accounts
            .iter_mut()
            .find(|a| a.account_id == id)
            .ok_or_else(invalid)?;
        {
            let mut providers = engine.providers.lock().map_err(|_| AiError::unavailable())?;
            if providers.get(ID).and_then(|p| p.registration()) == Some(id) {
                providers.remove(ID);
            }
            engine.invalidate_reviews();
            drop(providers);
        }
        let result = auth::revoke(account).await;
        account.credentials = None;
        self.save(&state)?;
        result
    }
}

struct LocalProvider {
    runtime: Arc<SignIn>,
    id: String,
    info: ProviderInfo,
}
impl Provider for LocalProvider {
    fn registration(&self) -> Option<&str> {
        Some(&self.id)
    }
    fn info(&self) -> ProviderInfo {
        self.info.clone()
    }
    fn complete(&self, input: Value) -> Completion<'_> {
        Box::pin(async move {
            let (token, _) = self.runtime.access(&self.id).await?;
            let response = client()?
                .post("https://api.openai.com/v1/responses")
                .bearer_auth(&token)
                .json(&body(&input, &self.info.model, true))
                .send()
                .await
                .map_err(|_| AiError::upstream())?;
            match response.status().as_u16() {
                401 => return Err(invalid()),
                429 => return Err(limit()),
                _ => {}
            }
            let bytes = read_limited(response).await?;
            let text = sse(std::str::from_utf8(&bytes).map_err(|_| AiError::upstream())?)?;
            if text.contains(&token) {
                return Err(AiError::upstream());
            }
            Ok(text)
        })
    }
}
fn limit() -> AiError {
    AiError::new("oauth_limit", "Check app usage in ChatGPT settings.")
}
fn sse(stream: &str) -> Result<String, AiError> {
    let mut output = None;
    let mut accumulated = String::new();
    for line in stream.lines() {
        let Some(data) = line.strip_prefix("data:").map(str::trim) else {
            continue;
        };
        if data == "[DONE]" || data.is_empty() {
            continue;
        }
        let event: Value = serde_json::from_str(data).map_err(|_| AiError::upstream())?;
        match event["type"].as_str() {
            Some("response.output_text.delta") => {
                accumulated.push_str(event["delta"].as_str().ok_or_else(AiError::upstream)?)
            }
            Some("response.completed") if output.is_none() => {
                let response = &event["response"];
                output = Some(if response.get("output").is_some() {
                    completed(response)?
                } else if !accumulated.is_empty() && response.get("status").is_none_or(|s| s == "completed") {
                    std::mem::take(&mut accumulated)
                } else {
                    return Err(AiError::upstream());
                });
            }
            Some(
                "response.incomplete" | "response.failed" | "error" | "response.completed" | "response.refusal.done",
            ) => {
                let code = event["response"]["error"]["code"]
                    .as_str()
                    .or_else(|| event["code"].as_str());
                return Err(match code {
                    Some("subscription_sharing_usage_limit_exceeded") => limit(),
                    Some("subscription_sharing_usage_unavailable") => {
                        AiError::new("oauth_unavailable", "ChatGPT plan usage is unavailable.")
                    }
                    _ => AiError::upstream(),
                });
            }
            _ => {}
        }
    }
    output.ok_or_else(AiError::upstream)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn completion_and_late_errors() {
        let partial = "data: {\"type\":\"response.output_text.delta\",\"delta\":\"ok\"}\n\n";
        assert!(sse(partial).is_err());
        let complete = format!("{partial}data: {{\"type\":\"response.completed\"}}\n\n");
        assert_eq!(sse(&complete).unwrap(), "ok");
        let failed = format!(
            "{complete}data: {{\"type\":\"response.failed\",\"response\":{{\"error\":{{\"code\":\"subscription_sharing_usage_limit_exceeded\"}}}}}}\n"
        );
        assert_eq!(sse(&failed).unwrap_err().code, "oauth_limit");
    }
}
