use crate::{AiError, ProviderConfig, ProviderInfo};
use reqwest::{Client, Url, redirect::Policy};
use serde_json::{Value, json};
use std::{pin::Pin, time::Duration};

const SKILL: &str = include_str!("../skills/plan-routing/SKILL.md");
pub(crate) const MAX_RESPONSE: usize = 256 * 1024;

pub(crate) type Completion<'a> = Pin<Box<dyn Future<Output = Result<String, AiError>> + Send + 'a>>;
pub(crate) trait Provider: Send + Sync {
    fn info(&self) -> ProviderInfo;
    fn complete(&self, input: Value) -> Completion<'_>;
    #[cfg(feature = "siwc")]
    fn registration(&self) -> Option<&str> {
        None
    }
    fn key_for(&self, _endpoint: &Url) -> Option<String> {
        None
    }
}

pub(crate) fn client() -> Result<Client, AiError> {
    Client::builder()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(75))
        .build()
        .map_err(|_| AiError::unavailable())
}

fn endpoint(raw: &str) -> Result<Url, AiError> {
    let mut url = Url::parse(raw.trim()).map_err(|_| AiError::invalid())?;
    let local = matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"));
    if (url.scheme() != "https" && !(url.scheme() == "http" && local))
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || raw.len() > 2048
    {
        return Err(AiError::invalid());
    }
    let path = url.path().trim_end_matches('/');
    let path = if path.is_empty() {
        "/v1/responses".to_owned()
    } else if path.ends_with("/responses") {
        path.to_owned()
    } else {
        format!("{path}/responses")
    };
    url.set_path(&path);
    Ok(url)
}

pub(crate) struct ApiProvider {
    info: ProviderInfo,
    endpoint: Url,
    api_key: String,
}

impl ApiProvider {
    pub(crate) fn configure(config: ProviderConfig, previous: Option<&dyn Provider>) -> Result<Self, AiError> {
        let ProviderConfig {
            provider_id,
            model,
            api_key,
            base_url,
        } = config;
        if !(1..=48).contains(&provider_id.len())
            || provider_id == "chatgpt"
            || !provider_id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
            || !(1..=128).contains(&model.len())
            || !model
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.:/".contains(&c))
            || crate::rules::sensitive(&model)
        {
            return Err(AiError::invalid());
        }
        let endpoint = endpoint(&base_url)?;
        let api_key = api_key
            .filter(|s| !s.is_empty())
            .or_else(|| previous.and_then(|p| p.key_for(&endpoint)))
            .ok_or_else(AiError::invalid)?;
        if api_key.len() > 4096
            || !api_key.bytes().all(|c| c.is_ascii_graphic())
            || api_key.starts_with("eyJ")
            || api_key.starts_with("oaiat-")
        {
            return Err(AiError::invalid());
        }
        let info = ProviderInfo {
            provider_id,
            model,
            origin: endpoint.origin().ascii_serialization(),
            account_label: None,
        };
        Ok(Self {
            info,
            endpoint,
            api_key,
        })
    }
}

pub(crate) fn body(input: &Value, model: &str, stream: bool) -> Value {
    let schema = json!({
        "type":"object","additionalProperties":false,"required":["summary","rules"],
        "properties":{"summary":{"type":"string"},"rules":{"type":"array","items":{
            "type":"object","additionalProperties":false,"required":["kind","value","target"],
            "properties":{"kind":{"type":"string","enum":["DOMAIN","DOMAIN-SUFFIX","IP-CIDR","IP-CIDR6","DST-PORT"]},
            "value":{"type":"string"}, "target":{"type":"string","enum":input["targets"]}}
        }}}
    });
    json!({
        "model": model, "store": false, "stream": stream,
        "instructions": SKILL,
        "input":[{"role":"user","content": input.to_string()}],
        "text":{"format":{"type":"json_schema","name":"routing_plan","strict":true,"schema":schema}}
    })
}

pub(crate) async fn read_limited(mut response: reqwest::Response) -> Result<Vec<u8>, AiError> {
    if !response.status().is_success() || response.content_length().is_some_and(|n| n > MAX_RESPONSE as u64) {
        return Err(AiError::upstream());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| AiError::upstream())? {
        if chunk.len() > MAX_RESPONSE - bytes.len() {
            return Err(AiError::upstream());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

pub(crate) fn completed(value: &Value) -> Result<String, AiError> {
    if value["status"] != "completed" || !value["error"].is_null() || !value["incomplete_details"].is_null() {
        return Err(AiError::upstream());
    }
    let mut text = String::new();
    for item in value["output"].as_array().ok_or_else(AiError::upstream)? {
        if item["type"] == "reasoning" {
            continue;
        }
        if item["type"] != "message"
            || item["role"] != "assistant"
            || item.get("status").is_some_and(|s| s != "completed")
        {
            return Err(AiError::upstream());
        }
        for part in item["content"].as_array().ok_or_else(AiError::upstream)? {
            if part["type"] != "output_text" {
                return Err(AiError::upstream());
            }
            text.push_str(part["text"].as_str().ok_or_else(AiError::upstream)?);
        }
    }
    if text.is_empty() {
        return Err(AiError::upstream());
    }
    Ok(text)
}

impl Provider for ApiProvider {
    fn info(&self) -> ProviderInfo {
        self.info.clone()
    }

    fn key_for(&self, endpoint: &Url) -> Option<String> {
        (&self.endpoint == endpoint).then(|| self.api_key.clone())
    }

    fn complete(&self, input: Value) -> Completion<'_> {
        Box::pin(async move {
            let payload = body(&input, &self.info.model, false);
            if self.api_key.len() >= 8 && payload.to_string().contains(&self.api_key) {
                return Err(AiError::sensitive());
            }
            let response = client()?
                .post(self.endpoint.clone())
                .bearer_auth(&self.api_key)
                .json(&payload)
                .send()
                .await
                .map_err(|_| AiError::upstream())?;
            let result = read_limited(response).await?;
            let value: Value = serde_json::from_slice(&result).map_err(|_| AiError::upstream())?;
            let text = completed(&value)?;
            if text.contains(&self.api_key) {
                return Err(AiError::upstream());
            }
            Ok(text)
        })
    }
}
