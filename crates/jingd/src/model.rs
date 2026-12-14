use crate::AnyError;
use jing_rules::RuleIntent;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::sync::Semaphore;

pub(crate) struct Model {
    client: reqwest::Client,
    url: reqwest::Url,
    key: String,
    name: String,
    slots: Semaphore,
}

impl Model {
    pub(crate) fn from_env() -> Result<Option<Self>, AnyError> {
        let get = |name| std::env::var(name).ok().filter(|s| !s.trim().is_empty());
        match (
            get("JING_MODEL"),
            get("JING_MODEL_API_KEY"),
            get("JING_MODEL_BASE_URL"),
        ) {
            (None, None, None) => Ok(None),
            (Some(name), Some(key), endpoint) => {
                let mut url = reqwest::Url::parse(
                    endpoint.as_deref().unwrap_or("https://api.openai.com/v1"),
                )?;
                if !url.username().is_empty()
                    || url.password().is_some()
                    || url.query().is_some()
                    || url.fragment().is_some()
                {
                    return Err(
                        "model URL cannot contain credentials, a query or a fragment".into(),
                    );
                }
                let local = matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"));
                if url.scheme() != "https" && !(url.scheme() == "http" && local) {
                    return Err(
                        "model URL must use HTTPS, except for an explicit loopback endpoint".into(),
                    );
                }
                url.path_segments_mut()
                    .map_err(|_| "invalid model base URL")?
                    .pop_if_empty()
                    .push("responses");
                Ok(Some(Self {
                    client: reqwest::Client::builder()
                        .no_proxy()
                        .timeout(Duration::from_secs(20))
                        .redirect(reqwest::redirect::Policy::none())
                        .build()?,
                    url,
                    key,
                    name,
                    slots: Semaphore::new(2),
                }))
            }
            _ => Err("JING_MODEL and JING_MODEL_API_KEY must be set together".into()),
        }
    }

    pub(crate) async fn plan(
        &self,
        text: &str,
        allowed: &[String],
    ) -> Result<RuleIntent, AnyError> {
        let _slot = self.slots.try_acquire()?;
        // Only explicitly configured policy labels and the user's text. No YAML, logs,
        // credentials, addresses, network probes, or filesystem access enter the model.
        let allowed: Vec<_> = allowed
            .iter()
            .filter(|s| s.chars().count() <= 100)
            .take(100)
            .collect();
        let request = json!({
            "model": self.name, "store": false, "stream": true,
            "instructions": include_str!("../../../skills/rule-planner/SKILL.md"),
            "input": json!({"request": text, "policy_labels": allowed}).to_string(),
            "text":{"format":{"type":"json_schema","name":"route_intent","strict":true,"schema":{
                "type":"object","additionalProperties":false,
                 "properties":{"intent":{"anyOf":[{"type":"null"},{"type":"object","additionalProperties":false,
                    "properties":{"kind":{"type":"string","enum":["domain","domain_suffix"]},
                        "domain":{"type":"string"}, "target":{"type":"string","enum":allowed}},
                    "required":["kind","domain","target"]}]}},
                "required":["intent"]
            }}}
        });
        let mut response = self
            .client
            .post(self.url.clone())
            .bearer_auth(&self.key)
            .json(&request)
            .send()
            .await?
            .error_for_status()?;
        let mut buffer = Vec::new();
        let mut count = 0;
        while let Some(chunk) = response.chunk().await? {
            count += chunk.len();
            if count > 128 * 1024 {
                return Err("model response exceeded size limit".into());
            }
            buffer.extend_from_slice(&chunk);
            while let Some(i) = buffer.iter().position(|&b| b == b'\n') {
                let line: Vec<_> = buffer.drain(..=i).collect();
                let line = std::str::from_utf8(&line)?.trim();
                let Some(data) = line.strip_prefix("data:").map(str::trim) else {
                    continue;
                };
                if data == "[DONE]" {
                    break;
                }
                let event: Value = serde_json::from_str(data)?;
                if event["type"] == "response.completed" {
                    return parse_completed(&event);
                }
                if matches!(
                    event["type"].as_str(),
                    Some("error" | "response.failed" | "response.incomplete")
                ) {
                    return Err("model did not complete".into());
                }
            }
        }
        Err("missing stream completion".into())
    }
}

fn parse_completed(event: &Value) -> Result<RuleIntent, AnyError> {
    if event["response"]["status"] != "completed" {
        return Err("model did not complete".into());
    }
    let mut texts = event["response"]["output"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| e["type"] == "message" && e["role"] == "assistant")
        .flat_map(|e| e["content"].as_array().into_iter().flatten())
        .filter(|e| e["type"] == "output_text")
        .filter_map(|e| e["text"].as_str());
    let text = texts.next().ok_or("no model output")?;
    if texts.next().is_some() {
        return Err("ambiguous model output".into());
    }
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Plan {
        intent: Option<RuleIntent>,
    }
    serde_json::from_str::<Plan>(text)?
        .intent
        .ok_or_else(|| "model declined intent".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn completed_requires_one_typed_assistant_result() {
        let mut event = json!({"response":{"status":"completed","output":[{"type":"message","role":"assistant","content":[
            {"type":"output_text","text":"{\"intent\":{\"kind\":\"domain\",\"domain\":\"example.com\",\"target\":\"DIRECT\"}}"}
        ]}]}});
        assert_eq!(parse_completed(&event).unwrap().target, "DIRECT");
        event["response"]["status"] = json!("incomplete");
        assert!(parse_completed(&event).is_err());
    }
}
