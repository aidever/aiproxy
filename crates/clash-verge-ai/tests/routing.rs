use clash_verge_ai::{
    AiError, Applied, ApplyRequest, Engine, Host, PreviewRequest, ProposeRequest, ProviderConfig, Reverted,
    RollbackRequest, Snapshot,
};
use serde_json::{Value, json};
use serde_yaml_ng::Mapping;
use std::{
    io::{BufRead as _, BufReader, Read as _, Write as _},
    net::TcpListener,
    sync::Mutex,
    thread,
    time::Duration,
};

// Same active-profile structure as Clash Verge's local-profile template, with
// canaries deliberately placed both inside and outside recognized proxy fields.
const PROFILE: &str = r#"
proxies:
  - { name: PRIVATE_ALIAS, type: ss, server: node.example.org, port: 443, password: SENTINEL_KEY }
  - { type: vmess, server: "https://invalid.test/private", port: 80 }
  - { type: unknown, server: unapproved.example.org, port: 80 }
proxy-groups:
  - {name: SelectGroup, type: select, proxies: [PRIVATE_ALIAS, DIRECT]}
proxy-providers:
  sub: {url: "https://subscription.example.org/private"}
rules:
  - DOMAIN,existing.test,DIRECT
  - MATCH,REJECT
secret: CONTROLLER_SECRET
"#;

struct Fixture(Mutex<u8>);

impl Host for Fixture {
    async fn snapshot(&self) -> Result<Snapshot, AiError> {
        let generation = *self.0.lock().unwrap();
        Ok(Snapshot {
            profile_id: "p1".into(),
            revision: generation.to_string(),
            config: serde_yaml_ng::from_str::<Mapping>(PROFILE).unwrap(),
        })
    }
    async fn apply_rules(&self, id: &str, rev: &str, rules: &[String]) -> Result<Applied, AiError> {
        assert_eq!((id, rev), ("p1", "0"));
        assert_eq!(rules, ["DOMAIN,example.org,SelectGroup"]);
        *self.0.lock().unwrap() = 1;
        Ok(Applied {
            revision: "1".into(),
            rollback_id: "undo1".into(),
        })
    }
    async fn rollback(&self, id: &str, rev: &str, key: &str) -> Result<Reverted, AiError> {
        assert_eq!((id, rev, key), ("p1", "1", "undo1"));
        *self.0.lock().unwrap() = 2;
        Ok(Reverted { revision: "2".into() })
    }
}

fn scripted(response: Value) -> (String, thread::JoinHandle<Value>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let observer = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut reader = BufReader::new(&stream);
        let mut len = 0;
        let mut bearer = false;
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert!(line.starts_with("POST /v1/responses "));
        loop {
            line.clear();
            reader.read_line(&mut line).unwrap();
            let header = line.trim().to_lowercase();
            if header.is_empty() {
                break;
            }
            if let Some(value) = header.strip_prefix("content-length: ") {
                len = value.parse::<usize>().unwrap();
            }
            bearer |= header == "authorization: bearer fixture-secret";
        }
        assert!(bearer);
        let mut body = vec![0u8; len];
        reader.read_exact(&mut body).unwrap();
        let output = response.to_string();
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            output.len(),
            output
        )
        .unwrap();
        serde_json::from_slice(&body).unwrap()
    });
    (base, observer)
}

fn configured(url: String) -> Engine {
    let engine = Engine::default();
    engine
        .configure_provider(ProviderConfig {
            provider_id: "fixture".into(),
            base_url: url,
            model: "test".into(),
            api_key: Some("fixture-secret".into()),
        })
        .unwrap();
    engine
}

fn request(include_endpoints: bool) -> ProposeRequest {
    ProposeRequest {
        profile_id: "p1".into(),
        revision: "0".into(),
        instruction: "Send example.org via SelectGroup".into(),
        include_endpoints,
        provider_id: "fixture".into(),
    }
}

fn output(rule: Value) -> Value {
    let plan = json!({"summary":"Selected group for one host", "rules":[rule]});
    json!({"status":"completed","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":plan.to_string()}]}]})
}

#[tokio::test]
async fn responses_projection_review_apply_and_revert() {
    for approve in [false, true] {
        let host = Fixture(Mutex::new(0));
        let (url, observer) = scripted(output(
            json!({"kind":"DOMAIN","value":"example.org","target":"GROUP_2"}),
        ));
        let engine = configured(url);
        let preview = engine.preview(&host, PreviewRequest::default()).await.unwrap();
        assert_eq!(preview.nodes.len(), 1);
        assert_eq!(preview.rule_count, 2);
        assert!(!serde_json::to_string(&preview).unwrap().contains("fixture-secret"));
        let proposal = engine.propose(&host, request(approve)).await.unwrap();
        let body = observer.join().unwrap();
        assert_eq!(body["store"], false);
        assert_eq!(body["text"]["format"]["strict"], true);
        let serialized = body.to_string();
        for secret in [
            "SelectGroup",
            "PRIVATE_ALIAS",
            "SENTINEL_KEY",
            "CONTROLLER_SECRET",
            "existing.test",
            "subscription.example.org",
            "unapproved.example.org",
            "fixture-secret",
        ] {
            assert!(!serialized.contains(secret), "leaked {secret}");
        }
        assert_eq!(serialized.contains("node.example.org"), approve);
        assert_eq!(*host.0.lock().unwrap(), 0);
        assert_eq!(proposal.diff.added, ["DOMAIN,example.org,SelectGroup"]);
        assert_eq!((proposal.diff.before_count, proposal.diff.after_count), (2, 3));
        let apply = || ApplyRequest {
            profile_id: "p1".into(),
            revision: "0".into(),
            proposal_id: proposal.proposal_id.clone(),
        };
        let applied = engine.apply(&host, apply()).await.unwrap();
        assert!(engine.apply(&host, apply()).await.is_err());
        let undone = engine
            .rollback(
                &host,
                RollbackRequest {
                    profile_id: "p1".into(),
                    revision: applied.revision,
                    rollback_id: applied.rollback_id,
                },
            )
            .await
            .unwrap();
        assert_eq!(undone.revision, "2");
    }
}

#[tokio::test]
async fn model_cannot_control_transport_or_escape_review() {
    let host = Fixture(Mutex::new(0));
    for bad in [
        json!({"kind":"DOMAIN","value":"example.org","target":"UNLISTED"}),
        json!({"kind":"DST-PORT","value":"65536","target":"DIRECT"}),
        json!({"kind":"DOMAIN","value":"example.org,REJECT\nMATCH","target":"DIRECT"}),
        json!({"kind":"DOMAIN","value":"existing.test","target":"REJECT"}),
        json!({"kind":"IP-CIDR","value":"0.0.0.0/0","target":"DIRECT"}),
        json!({"kind":"DOMAIN","value":"example.org","target":"DIRECT","command":"other"}),
    ] {
        let (url, thread) = scripted(output(bad));
        let result = configured(url).propose(&host, request(false)).await;
        thread.join().unwrap();
        assert_eq!(result.err().unwrap().code, "invalid_proposal");
    }
    let mut incomplete = output(json!({"kind":"DOMAIN","value":"example.org","target":"DIRECT"}));
    incomplete["status"] = json!("incomplete");
    let (url, observer) = scripted(incomplete);
    assert!(configured(url).propose(&host, request(false)).await.is_err());
    observer.join().unwrap();
    assert_eq!(*host.0.lock().unwrap(), 0);
}

#[tokio::test]
async fn account_replacement_invalidates_review_even_for_the_same_provider_id() {
    let host = Fixture(Mutex::new(0));
    let (url, observer) = scripted(output(
        json!({"kind":"DOMAIN","value":"example.org","target":"GROUP_2"}),
    ));
    let engine = configured(url.clone());
    let proposal = engine.propose(&host, request(false)).await.unwrap();
    observer.join().unwrap();
    engine
        .configure_provider(ProviderConfig {
            provider_id: "fixture".into(),
            model: "test".into(),
            base_url: url,
            api_key: Some("replacement".into()),
        })
        .unwrap();
    let result = engine
        .apply(
            &host,
            ApplyRequest {
                profile_id: "p1".into(),
                revision: "0".into(),
                proposal_id: proposal.proposal_id,
            },
        )
        .await;
    assert_eq!(result.err().unwrap().code, "conflict");
    assert_eq!(*host.0.lock().unwrap(), 0);
}

#[tokio::test]
async fn stale_proposal_is_not_replayed_or_retargeted() {
    let host = Fixture(Mutex::new(0));
    let (url, thread) = scripted(output(json!({"kind":"DOMAIN","value":"example.org","target":"DIRECT"})));
    let engine = configured(url);
    let proposal = engine.propose(&host, request(false)).await.unwrap();
    thread.join().unwrap();
    *host.0.lock().unwrap() = 5;
    let result = engine
        .apply(
            &host,
            ApplyRequest {
                profile_id: "p1".into(),
                revision: "0".into(),
                proposal_id: proposal.proposal_id,
            },
        )
        .await;
    assert_eq!(result.err().unwrap().code, "conflict");
    let engine = configured("https://example.org/v1".into());
    assert!(
        engine
            .configure_provider(ProviderConfig {
                provider_id: "fixture".into(),
                model: "test".into(),
                base_url: "https://other.test/v1".into(),
                api_key: None
            })
            .is_err()
    );
    let mut r = request(false);
    r.revision = "5".into();
    r.instruction = "use https://subscription.example.org".into();
    assert_eq!(engine.propose(&host, r).await.err().unwrap().code, "sensitive_input");
}
