use super::{Account, Credentials, OpenLocal, invalid, now};
use crate::{
    AiError,
    provider::{client, read_limited},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use reqwest::Url;
use ring::{digest, signature};
use serde::Deserialize;
use serde_json::Value;
use std::{net::Ipv4Addr, time::Duration};
use tokio::{
    io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader},
    net::TcpListener,
    time::timeout,
};

const ISSUER: &str = "https://auth.openai.com";
const TOKEN: &str = "https://auth.openai.com/api/accounts/oauth/token";
const DYNAMIC: &str = "dynamic_agent_client";
const RESOURCE: &str = "https://api.openai.com/v1";

fn random() -> Result<String, AiError> {
    let mut buf = [0; 32];
    getrandom::fill(&mut buf).map_err(|_| invalid())?;
    Ok(B64.encode(buf))
}
fn cancelled() -> AiError {
    AiError::new("oauth_cancelled", "Sign-in expired or was cancelled.")
}

fn callback(line: &str, state: &str, old: Option<&str>) -> Result<Option<(String, String)>, AiError> {
    let Some(query) = line
        .strip_prefix("GET /auth/callback?")
        .and_then(|s| s.split_once(' '))
        .map(|p| p.0)
    else {
        return Ok(None);
    };
    let url = Url::parse(&format!("http://127.0.0.1/?{query}")).map_err(|_| invalid())?;
    let mut fields = std::collections::HashMap::new();
    for (key, value) in url.query_pairs() {
        if fields.insert(key.into_owned(), value.into_owned()).is_some() {
            return Ok(None);
        }
    }
    if fields.get("state").map(String::as_str) != Some(state) {
        return Ok(None);
    }
    if fields.contains_key("error") {
        return Err(cancelled());
    }
    let code = fields.remove("code").filter(|s| !s.is_empty()).ok_or_else(invalid)?;
    let id = fields
        .remove("client_id")
        .or_else(|| old.map(str::to_owned))
        .filter(|id| {
            !id.is_empty()
                && id != DYNAMIC
                && id.len() < 256
                && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        })
        .ok_or_else(invalid)?;
    if old.is_some_and(|expected| expected != id) {
        return Err(invalid());
    }
    Ok(Some((id, code)))
}

async fn receive(listener: TcpListener, state: &str, old: Option<&str>) -> Result<(String, String), AiError> {
    loop {
        let (mut stream, _) = listener.accept().await.map_err(|_| invalid())?;
        let mut line = String::new();
        let mut reader = BufReader::new((&mut stream).take(8192));
        if !matches!(
            timeout(Duration::from_secs(2), reader.read_line(&mut line)).await,
            Ok(Ok(_))
        ) || !line.ends_with('\n')
        {
            continue;
        }
        let result = callback(&line, state, old);
        let status = if matches!(result, Ok(Some(_))) {
            "200 OK"
        } else {
            "400 Bad Request"
        };
        let page = format!(
            "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nCache-Control: no-store\r\n\
             Referrer-Policy: no-referrer\r\nConnection: close\r\n\r\nReturn to Jing to check your sign-in."
        );
        let _ = stream.write_all(page.as_bytes()).await;
        if let Some(valid) = result? {
            return Ok(valid);
        }
    }
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    id_token: Option<String>,
    expires_in: u64,
    token_type: String,
    scope: Option<String>,
}
fn scope_error() -> AiError {
    AiError::new("oauth_scope", "ChatGPT plan usage has not been authorized.")
}
fn grant(s: &str) -> bool {
    ["resource.invoke", "chatgpt.tokens.use.direct"]
        .iter()
        .all(|p| s.split_ascii_whitespace().any(|s| s == *p))
}
async fn exchange(form: &[(&str, &str)], previous: Option<&Credentials>) -> Result<Credentials, AiError> {
    let mut response = client()?
        .post(TOKEN)
        .form(form)
        .send()
        .await
        .map_err(|_| AiError::upstream())?;
    if response.status().is_client_error() {
        if previous.is_none() && response.status().as_u16() == 400 {
            let mut data = Vec::new();
            while let Ok(Some(part)) = response.chunk().await {
                if part.len() > 8192 - data.len() {
                    return Err(invalid());
                }
                data.extend_from_slice(&part);
            }
            if serde_json::from_slice::<Value>(&data).is_ok_and(|v| v["error"] == "invalid_grant") {
                return Err(AiError::new("invalid_grant", "A fresh authorization is required."));
            }
        }
        return Err(invalid());
    }
    let t: TokenResponse = serde_json::from_slice(&read_limited(response).await?).map_err(|_| invalid())?;
    let scope = t
        .scope
        .or_else(|| previous.map(|p| p.scope.clone()))
        .filter(|s| grant(s))
        .ok_or_else(scope_error)?;
    if t.access_token.is_empty() || t.expires_in == 0 || !t.token_type.eq_ignore_ascii_case("Bearer") {
        return Err(invalid());
    }
    Ok(Credentials {
        access_token: t.access_token,
        scope,
        refresh_token: t
            .refresh_token
            .or_else(|| previous.map(|p| p.refresh_token.clone()))
            .filter(|s| !s.is_empty())
            .ok_or_else(invalid)?,
        id_token: previous
            .map(|p| p.id_token.clone())
            .or(t.id_token)
            .filter(|s| !s.is_empty())
            .ok_or_else(invalid)?,
        expires: now()?.checked_add(t.expires_in).ok_or_else(invalid)?,
    })
}

async fn fetch(url: &str) -> Result<Value, AiError> {
    let response = client()?.get(url).send().await.map_err(|_| AiError::upstream())?;
    serde_json::from_slice(&read_limited(response).await?).map_err(|_| invalid())
}
fn unpack(s: &str) -> Result<Value, AiError> {
    serde_json::from_slice(&B64.decode(s).map_err(|_| invalid())?).map_err(|_| invalid())
}
fn verify(jwt: &str, keys: &Value, id: &str, nonce: &str) -> Result<Value, AiError> {
    let mut parts = jwt.split('.');
    let head = parts.next().ok_or_else(invalid)?;
    let payload = parts.next().ok_or_else(invalid)?;
    let sig = B64.decode(parts.next().ok_or_else(invalid)?).map_err(|_| invalid())?;
    let hdr = unpack(head)?;
    if parts.next().is_some() || hdr["alg"] != "RS256" {
        return Err(invalid());
    }
    let kid = hdr["kid"].as_str().ok_or_else(invalid)?;
    let key = keys["keys"]
        .as_array()
        .and_then(|keys| {
            keys.iter().find(|k| {
                k["kid"] == kid
                    && k["kty"] == "RSA"
                    && k.get("use").is_none_or(|v| v == "sig")
                    && k.get("alg").is_none_or(|v| v == "RS256")
            })
        })
        .ok_or_else(invalid)?;
    let part = |k: &str| B64.decode(key[k].as_str().ok_or_else(invalid)?).map_err(|_| invalid());
    let public = signature::RsaPublicKeyComponents {
        n: part("n")?,
        e: part("e")?,
    };
    public
        .verify(
            &signature::RSA_PKCS1_2048_8192_SHA256,
            format!("{head}.{payload}").as_bytes(),
            &sig,
        )
        .map_err(|_| invalid())?;
    let claims = unpack(payload)?;
    let aud = &claims["aud"];
    let valid = aud == id
        || aud
            .as_array()
            .is_some_and(|a| a.iter().any(|v| v == id) && (a.len() == 1 || claims["azp"] == id));
    if !valid
        || claims["iss"] != ISSUER
        || claims["nonce"] != nonce
        || claims["exp"].as_u64().unwrap_or_default() <= now()?
        || claims["sub"].as_str().is_none_or(str::is_empty)
        || claims.get("azp").is_some_and(|v| v != id)
    {
        return Err(invalid());
    }
    Ok(claims)
}

struct Grant {
    client_id: String,
    code: String,
    verifier: String,
    redirect: String,
    nonce: String,
}
impl Grant {
    async fn redeem(&self) -> Result<Credentials, AiError> {
        exchange(
            &[
                ("grant_type", "authorization_code"),
                ("client_id", &self.client_id),
                ("code", &self.code),
                ("code_verifier", &self.verifier),
                ("redirect_uri", &self.redirect),
                ("resource", RESOURCE),
            ],
            None,
        )
        .await
    }
}
async fn authorize(
    local: &dyn OpenLocal,
    host: &str,
    client_id: Option<&str>,
    hint: Option<&str>,
) -> Result<Grant, AiError> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .map_err(|_| AiError::unavailable())?;
    let port = listener.local_addr().map_err(|_| invalid())?.port();
    let redirect = format!("http://127.0.0.1:{port}/auth/callback");
    let state = random()?;
    let nonce = random()?;
    let verifier = random()?;
    let challenge = B64.encode(digest::digest(&digest::SHA256, verifier.as_bytes()));
    let mut url = Url::parse("https://auth.openai.com/api/accounts/authorize").map_err(|_| invalid())?;
    url.query_pairs_mut().extend_pairs([
        ("client_id", client_id.unwrap_or(DYNAMIC)),
        ("ext_agent_host_id", host),
        ("redirect_uri", &redirect),
        ("response_type", "code"),
        (
            "scope",
            "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct",
        ),
        ("resource", RESOURCE),
        ("state", &state),
        ("nonce", &nonce),
        ("code_challenge_method", "S256"),
        ("code_challenge", &challenge),
    ]);
    if client_id.is_some() {
        if let Some(hint) = hint {
            url.query_pairs_mut().append_pair("id_token_hint", hint);
        }
    } else {
        url.query_pairs_mut().append_pair("agent_name_hint", "Jing");
    }
    local.open_browser(url.as_str())?;
    let (client_id, code) = receive(listener, &state, client_id).await?;
    Ok(Grant {
        client_id,
        code,
        verifier,
        redirect,
        nonce,
    })
}

async fn register(local: &dyn OpenLocal, host: &str, old: Option<&Account>) -> Result<(Grant, Credentials), AiError> {
    let hint = old.and_then(|a| a.credentials.as_ref()).map(|t| t.id_token.as_str());
    let mut grant = authorize(local, host, old.map(|a| a.client_id.as_str()), hint).await?;
    let mut exchange = grant.redeem().await;
    if matches!(&exchange, Err(err) if err.code == "invalid_grant") {
        // Never replay an expired code or register a second client. Keep only
        // the issued ID and create a fresh loopback/state/nonce/PKCE attempt.
        let client_id = grant.client_id;
        grant = authorize(local, host, Some(&client_id), hint).await?;
        exchange = grant.redeem().await;
    }
    match exchange {
        Err(err) if err.code == "invalid_grant" => Err(invalid()),
        result => Ok((grant, result?)),
    }
}

pub(super) async fn connect(local: &dyn OpenLocal, host: &str, old: Option<&Account>) -> Result<Account, AiError> {
    let (grant, tokens) = timeout(Duration::from_secs(120), register(local, host, old))
        .await
        .map_err(|_| cancelled())??;
    let Grant { client_id, nonce, .. } = grant;
    let keys = fetch("https://auth.openai.com/.well-known/jwks.json").await?;
    let claims = verify(&tokens.id_token, &keys, &client_id, &nonce)?;
    let subject = claims["sub"].as_str().ok_or_else(invalid)?.to_owned();
    if old.is_some_and(|a| a.subject != subject) {
        return Err(invalid());
    }
    let account_id = match old {
        Some(a) => a.account_id.clone(),
        None => crate::ticket()?,
    };
    let display = claims["email"]
        .as_str()
        .filter(|s| s.len() <= 128 && !s.chars().any(char::is_control))
        .unwrap_or("ChatGPT");
    let label = format!("{display} · {}", account_id.get(..6).ok_or_else(invalid)?);
    Ok(Account {
        account_id,
        label,
        subject,
        client_id,
        credentials: Some(tokens),
    })
}
pub(super) async fn refresh(account: &Account) -> Result<Credentials, AiError> {
    let old = account.credentials.as_ref().ok_or_else(invalid)?;
    exchange(
        &[
            ("grant_type", "refresh_token"),
            ("client_id", &account.client_id),
            ("refresh_token", &old.refresh_token),
            ("resource", RESOURCE),
        ],
        Some(old),
    )
    .await
}
pub(super) async fn revoke(account: &Account) -> Result<(), AiError> {
    let Some(t) = &account.credentials else { return Ok(()) };
    for attempt in 0..=1 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        let result = timeout(Duration::from_secs(8), revoke_once(t, &account.client_id)).await;
        match result {
            Ok(Ok(())) => return Ok(()),
            Ok(Err(err)) if err.code != "upstream_failed" => return Err(err),
            _ => {}
        }
    }
    Err(AiError::upstream())
}

async fn revoke_once(t: &Credentials, client_id: &str) -> Result<(), AiError> {
    let doc = fetch("https://auth.openai.com/.well-known/openid-configuration").await?;
    let url = Url::parse(doc["revocation_endpoint"].as_str().ok_or_else(invalid)?).map_err(|_| invalid())?;
    if url.origin().ascii_serialization() != ISSUER || doc["issuer"] != ISSUER {
        return Err(invalid());
    }
    let response = client()?
        .post(url)
        .form(&[
            ("token", t.refresh_token.as_str()),
            ("token_type_hint", "refresh_token"),
            ("client_id", client_id),
        ])
        .send()
        .await
        .map_err(|_| AiError::upstream())?;
    match response.status().as_u16() {
        200 => Ok(()),
        500..=599 => Err(AiError::upstream()),
        _ => Err(invalid()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Browser;
    impl OpenLocal for Browser {
        fn load(&self) -> Result<Option<String>, AiError> {
            Err(invalid())
        }
        fn lock(&self) -> Result<std::fs::File, AiError> {
            Err(invalid())
        }
        fn save(&self, _: &str) -> Result<(), AiError> {
            Err(invalid())
        }
        fn open_browser(&self, url: &str) -> Result<(), AiError> {
            let url = Url::parse(url).unwrap();
            let args = url
                .query_pairs()
                .into_owned()
                .collect::<std::collections::HashMap<_, _>>();
            assert_eq!(url.origin().ascii_serialization(), ISSUER);
            assert_eq!(args["code_challenge_method"], "S256");
            assert_eq!(args["resource"], RESOURCE);
            assert!(grant(&args["scope"]));
            assert!(!args.contains_key("code_verifier"));
            let issued = if args["client_id"] == DYNAMIC {
                assert_eq!(args["agent_name_hint"], "Jing");
                "&client_id=oaiapp_saved"
            } else {
                assert_eq!(args["client_id"], "oaiapp_saved");
                assert!(!args.contains_key("agent_name_hint"));
                ""
            };
            let redirect = Url::parse(&args["redirect_uri"]).unwrap();
            assert_eq!(redirect.host_str(), Some("127.0.0.1"));
            assert_eq!(redirect.path(), "/auth/callback");
            let request = format!(
                "GET /auth/callback?state={}&code=sample{issued} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
                args["state"]
            );
            tokio::spawn(async move {
                let mut stream = tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, redirect.port().unwrap()))
                    .await
                    .unwrap();
                stream.write_all(request.as_bytes()).await.unwrap();
            });
            Ok(())
        }
    }
    #[tokio::test]
    async fn new_and_returning_registration_use_real_loopback_without_network_exchange() {
        let first = timeout(Duration::from_secs(3), authorize(&Browser, "test-host", None, None))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(first.client_id, "oaiapp_saved");
        let next = timeout(
            Duration::from_secs(3),
            authorize(&Browser, "test-host", Some(&first.client_id), None),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(first.client_id, next.client_id);
        assert_ne!(first.verifier, next.verifier);
        assert_ne!(first.nonce, next.nonce);
    }

    #[test]
    fn state_client_and_scope_are_all_mandatory() {
        assert!(
            callback("GET /auth/callback?state=x&code=c&client_id=a HTTP/1.1", "s", None)
                .unwrap()
                .is_none()
        );
        assert!(
            callback("GET /auth/callback?state=s&code=c&client_id=a HTTP/1.1", "s", None)
                .unwrap()
                .is_some()
        );
        assert!(callback("GET /auth/callback?state=s&code=c&client_id=a HTTP/1.1", "s", Some("b")).is_err());
        assert!(callback("GET /auth/callback?state=s&error=access_denied HTTP/1.1", "s", None).is_err());
        assert!(!grant("openid profile email offline_access"));
        assert!(grant("resource.invoke chatgpt.tokens.use.direct"));
    }
}
