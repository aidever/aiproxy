pub(super) struct Subscription {
    pub name: String,
    pub url: String,
    pub yaml: String,
}

pub(super) async fn download(input: &str, name: Option<&str>) -> Result<Subscription, String> {
    const LIMIT: usize = 1_048_576;
    if input.len() > 8192 {
        return Err("The subscription URL is too long.".into());
    }
    let url = reqwest::Url::parse(input.trim()).map_err(|_| "Enter a valid HTTPS subscription URL.")?;
    if url.scheme() != "https"
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err("Only HTTPS subscription URLs without embedded login are supported.".into());
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(15))
        .user_agent("Jing/0.1 (Android)")
        .build()
        .map_err(|_| "Unable to prepare the HTTPS connection.")?;
    let mut response = client
        .get(url.clone())
        .send()
        .await
        .map_err(|_| "The subscription could not be downloaded.")?;
    if !response.status().is_success() || response.content_length().is_some_and(|n| n > LIMIT as u64) {
        return Err("The server did not return a supported subscription document.".into());
    }
    let headers = response.headers().clone();
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "The subscription download was interrupted.")?
    {
        if bytes.len().saturating_add(chunk.len()) > LIMIT {
            return Err("The subscription exceeded 1 MiB.".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    let yaml = std::str::from_utf8(&bytes).map_err(|_| "The subscription is not valid UTF-8.")?;
    let document = clash_verge_subscription::decode_subscription(&url, &headers, yaml)
        .map_err(|_| "The subscription is not a supported Mihomo YAML profile.")?;
    validate_android_profile(document.body)?;
    let caption: String = name
        .or(url.host_str())
        .unwrap_or("Subscription")
        .chars()
        .filter(|c| !c.is_control())
        .take(120)
        .collect();
    let caption = if caption.trim().is_empty() {
        "Subscription"
    } else {
        &caption
    };
    Ok(Subscription {
        name: caption.into(),
        url: url.as_str().into(),
        yaml: document.body.into(),
    })
}

pub(super) fn validate_android_profile(yaml: &str) -> Result<(), String> {
    let mapping: serde_yaml_ng::Mapping =
        serde_yaml_ng::from_str(yaml).map_err(|_| "This file must be a valid Mihomo YAML mapping.")?;
    if mapping
        .get("rules")
        .and_then(serde_yaml_ng::Value::as_sequence)
        .is_none_or(Vec::is_empty)
    {
        return Err("Import a complete profile with an explicit rules section.".into());
    }
    if mapping.contains_key("listeners") {
        return Err("Custom listeners are not supported on Android.".into());
    }
    for kind in ["proxy-providers", "rule-providers"] {
        let Some(value) = mapping.get(kind) else { continue };
        let providers = value
            .as_mapping()
            .filter(|items| items.len() <= 64)
            .ok_or_else(|| format!("Invalid {kind} mapping."))?;
        for (name, value) in providers {
            let provider = value.as_mapping().ok_or_else(|| format!("Invalid {kind} entry."))?;
            let mode = provider.get("type").and_then(serde_yaml_ng::Value::as_str);
            if mode != Some("inline") || provider.contains_key("url") || provider.contains_key("path") {
                return Err(format!(
                    "Android supports offline inline {kind}; remote URLs and local provider paths are not supported."
                ));
            }
            if name.as_str().is_none()
                || provider
                    .get("payload")
                    .and_then(serde_yaml_ng::Value::as_sequence)
                    .is_none_or(|data| data.is_empty() || data.len() > 50000)
            {
                return Err(format!("Invalid inline {kind} name or payload."));
            }
        }
    }
    Ok(())
}
