//! Tauri-free configuration service for explicit loopback proxy deployments.
//! The upstream renderer still owns rule ordering and config normalization.
use anyhow::{Context, Result, anyhow, bail, ensure};
use clash_verge_config_render::{ChainItem, ChainType, RenderProfile, RenderSettings, SeqMap};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use serde_yaml_ng::{Mapping, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions},
    io::Write,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tempfile::NamedTempFile;
use tokio::{
    process::{Child, Command},
    sync::Mutex,
    time::{sleep, timeout},
};
use uuid::Uuid;

#[derive(Clone)]
pub struct Options {
    pub mihomo: PathBuf,
    pub profile: PathBuf,
    pub state: PathBuf,
    pub control_port: u16,
    pub mixed_port: u16,
}
#[derive(Clone)]
pub struct ConfigSnapshot {
    pub profile_id: String,
    pub revision: String,
    pub config: Mapping,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub revision: String,
    pub rollback_id: String,
}
#[derive(Clone, Serialize, Deserialize)]
struct Undo {
    id: String,
    overlay: Vec<String>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Document {
    source_digest: String,
    revision: String,
    overlay: Vec<String>,
    undo: Option<Undo>,
}

fn private_dir(path: &Path) -> Result<()> {
    std::fs::create_dir_all(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let metadata = std::fs::symlink_metadata(path)?;
        ensure!(
            !metadata.file_type().is_symlink(),
            "private workspace must not be a symlink"
        );
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

struct MihomoHost {
    binary: PathBuf,
    home: PathBuf,
    port: u16,
    secret: String,
    http: reqwest::Client,
}
impl MihomoHost {
    fn request(&self, method: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.http
            .request(method, format!("http://127.0.0.1:{}{path}", self.port))
            .bearer_auth(&self.secret)
    }
    async fn get(&self, path: &str) -> Result<Json> {
        let response = self
            .request(reqwest::Method::GET, path)
            .send()
            .await?
            .error_for_status()?;
        Ok(response.json().await?)
    }
    async fn validate(&self, config: &Path) -> Result<()> {
        let mut check = Command::new(&self.binary);
        check
            .arg("-t")
            .arg("-d")
            .arg(&self.home)
            .arg("-f")
            .arg(config)
            .kill_on_drop(true)
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        ensure!(
            timeout(Duration::from_secs(12), check.status()).await??.success(),
            "Mihomo refused candidate configuration"
        );
        Ok(())
    }
    async fn start(&self, config: &Path, mixed_port: u16) -> Result<Child> {
        let mut child = Command::new(&self.binary)
            .arg("-d")
            .arg(&self.home)
            .arg("-f")
            .arg(config)
            .kill_on_drop(true)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        for _ in 0..80 {
            ensure!(child.try_wait()?.is_none(), "Mihomo exited during startup");
            if self.get("/rules").await.is_ok()
                && timeout(
                    Duration::from_millis(250),
                    tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, mixed_port)),
                )
                .await
                .is_ok_and(|result| result.is_ok())
            {
                return Ok(child);
            }
            sleep(Duration::from_millis(100)).await;
        }
        bail!("Mihomo controller did not become ready");
    }
    async fn activate(&self, candidate: &Path, overlay: &[String]) -> Result<()> {
        let path = candidate
            .to_str()
            .ok_or_else(|| anyhow!("configuration path is not UTF-8"))?;
        self.request(reqwest::Method::PUT, "/configs?force=true")
            .json(&serde_json::json!({ "path": path }))
            .send()
            .await?
            .error_for_status()?;
        let view = self.get("/rules").await?;
        let runtime_rules = view["rules"]
            .as_array()
            .context("Mihomo didn't return effective rules")?;
        for (expected, actual) in overlay.iter().zip(runtime_rules) {
            let (kind, value, target) = parse_rule(expected).context("invalid persisted overlay")?;
            let actual_kind = normalize_kind(actual["type"].as_str().unwrap_or_default());
            let expected_kind = normalize_kind(kind);
            // Mihomo reports both CIDR families as IPCIDR. Accept the alias
            // only for a valid IPv6 payload and still require exact readback.
            let matching_kind = expected_kind == actual_kind
                || (expected_kind == "ipcidr6"
                    && actual_kind == "ipcidr"
                    && value.split_once('/').is_some_and(|(ip, prefix)| {
                        ip.parse::<std::net::Ipv6Addr>().is_ok() && prefix.parse::<u8>().is_ok_and(|p| p <= 128)
                    }));
            ensure!(
                matching_kind && actual["payload"].as_str() == Some(value) && actual["proxy"].as_str() == Some(target),
                "Mihomo rule readback differs from candidate"
            );
        }
        ensure!(runtime_rules.len() >= overlay.len(), "Mihomo dropped a candidate rule");
        Ok(())
    }
}

pub struct ConfigService {
    _lock: File,
    profile_id: String,
    base: Mapping,
    state_path: PathBuf,
    mixed_port: u16,
    mihomo: MihomoHost,
    document: Mutex<Document>,
    process: Mutex<Child>,
    _boot_config: NamedTempFile,
    usable: AtomicBool,
}

impl ConfigService {
    pub async fn start(options: Options) -> Result<Arc<Self>> {
        ensure!(
            options.control_port != 0 && options.mixed_port != 0 && options.control_port != options.mixed_port,
            "select distinct nonzero loopback ports"
        );
        private_dir(&options.state)?;
        let state = std::fs::canonicalize(&options.state)?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(state.join("lock"))?;
        lock.try_lock()
            .map_err(|_| anyhow!("state directory is already in use"))?;
        let profile = std::fs::canonicalize(&options.profile)?;
        let source = tokio::fs::read(&profile).await?;
        let source_digest = Sha256::digest(&source)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let profile_id = source_digest[..16].to_owned();
        let state_path = state.join("confirmed.json");
        let document = match tokio::fs::read(&state_path).await {
            Ok(data) => {
                let doc: Document = serde_json::from_slice(&data).context("invalid confirmed state")?;
                ensure!(
                    doc.source_digest == source_digest,
                    "profile changed; use a new state directory to start a new profile"
                );
                doc
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Document {
                source_digest,
                revision: Uuid::new_v4().to_string(),
                overlay: vec![],
                undo: None,
            },
            Err(e) => return Err(e.into()),
        };
        let home = state.join("mihomo");
        private_dir(&home)?;
        let bundle = clash_verge_runtime_bundle::collect_runtime_bundle(&profile)
            .await
            .context("invalid upstream runtime bundle")?;
        let base = bundle
            .config
            .as_mapping()
            .cloned()
            .context("expected a Clash profile mapping")?;
        for asset in bundle.assets {
            let path = home.join(asset.destination.as_str());
            if let Some(parent) = path.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            let mut file = NamedTempFile::new_in(path.parent().context("invalid runtime destination")?)?;
            file.write_all(&tokio::fs::read(asset.source).await?)?;
            file.persist(path)?;
        }
        let mihomo = MihomoHost {
            binary: std::fs::canonicalize(&options.mihomo)?,
            home,
            port: options.control_port,
            secret: Uuid::new_v4().simple().to_string(),
            http: reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_millis(250))
                .timeout(Duration::from_secs(3))
                .build()?,
        };
        let initial = stage(&mihomo, &base, &document.overlay, options.mixed_port).await?;
        mihomo.validate(initial.path()).await?;
        let child = mihomo.start(initial.path(), options.mixed_port).await?;
        // Persist initial revision so a restart cannot accidentally re-accept stale proposals.
        save_document(&state_path, &document)?;
        Ok(Arc::new(Self {
            _lock: lock,
            profile_id,
            base,
            state_path,
            mixed_port: options.mixed_port,
            mihomo,
            document: Mutex::new(document),
            process: Mutex::new(child),
            _boot_config: initial,
            usable: AtomicBool::new(true),
        }))
    }

    /// Called only by the shell after it reserves exclusive runtime ownership.
    pub async fn stop(&self) -> Result<()> {
        self.usable.store(false, Ordering::Release);
        self.process.lock().await.kill().await?;
        Ok(())
    }

    pub async fn renew_revision(&self) -> Result<()> {
        let mut guard = self.document.lock().await;
        let mut next = guard.clone();
        next.revision = Uuid::new_v4().to_string();
        save_document(&self.state_path, &next)?;
        *guard = next;
        Ok(())
    }

    pub fn usable(&self) -> bool {
        self.usable.load(Ordering::Acquire)
    }

    pub async fn snapshot(&self) -> Result<ConfigSnapshot> {
        ensure!(self.usable(), "active state cannot be confirmed");
        let current = self.document.lock().await;
        let config = render(&self.mihomo, &self.base, &current.overlay, self.mixed_port).await;
        Ok(ConfigSnapshot {
            profile_id: self.profile_id.clone(),
            revision: current.revision.clone(),
            config,
        })
    }

    pub async fn status(&self) -> Result<Json> {
        ensure!(self.usable(), "active state cannot be confirmed");
        let guard = self.document.lock().await;
        Ok(
            serde_json::json!({ "profileId": self.profile_id, "revision":guard.revision,
            "mixedPort": self.mixed_port, "core": self.mihomo.get("/version").await?,
            "capabilities": { "rules": true, "systemProxy": false, "tun": false } }),
        )
    }

    pub async fn runtime_view(&self, view: &str) -> Result<Json> {
        ensure!(self.usable(), "active state cannot be confirmed");
        let _guard = self.document.lock().await;
        let route = match view {
            "rules" => "/rules",
            _ => bail!("unsupported read-only view"),
        };
        self.mihomo.get(route).await
    }

    pub async fn selectors(&self) -> Result<Json> {
        ensure!(self.usable(), "active state cannot be confirmed");
        let guard = self.document.lock().await;
        let live = self.mihomo.get("/proxies").await?;
        let proxies = live["proxies"].as_object().context("invalid proxy view")?;
        let rendered = render(&self.mihomo, &self.base, &guard.overlay, self.mixed_port).await;
        let names = rendered
            .get("proxy-groups")
            .and_then(Value::as_sequence)
            .into_iter()
            .flatten()
            .filter_map(|g| g.get("name").and_then(Value::as_str));
        let groups = names
            .filter_map(|name| {
                let item = proxies.get(name)?;
                (item["type"].as_str()? == "Selector").then_some(serde_json::json!({
                    "name":name, "now":item["now"].as_str(), "members":item["all"].as_array(),
                }))
            })
            .collect::<Vec<_>>();
        Ok(serde_json::json!({"profileId":self.profile_id,"revision":guard.revision,"groups":groups}))
    }

    pub async fn select_proxy(&self, profile_id: &str, revision: &str, group: &str, node: &str) -> Result<Json> {
        let guard = self.document.lock().await;
        self.require_current(&guard, profile_id, revision)?;
        ensure!(
            !group.is_empty() && group.len() <= 640 && !node.is_empty() && node.len() <= 640,
            "invalid node selection"
        );
        let rendered = render(&self.mihomo, &self.base, &guard.overlay, self.mixed_port).await;
        ensure!(
            rendered
                .get("proxy-groups")
                .and_then(Value::as_sequence)
                .into_iter()
                .flatten()
                .any(|g| g.get("name").and_then(Value::as_str) == Some(group)),
            "invalid node selection"
        );
        let mut addr = reqwest::Url::parse(&format!("http://127.0.0.1:{}/proxies", self.mihomo.port))?;
        addr.path_segments_mut()
            .map_err(|_| anyhow!("invalid controller address"))?
            .push(group);
        let read = || self.mihomo.http.get(addr.clone()).bearer_auth(&self.mihomo.secret);
        let live: Json = read().send().await?.error_for_status()?.json().await?;
        ensure!(
            live["type"] == "Selector"
                && live["all"]
                    .as_array()
                    .is_some_and(|items| items.iter().any(|n| n.as_str() == Some(node))),
            "invalid node selection"
        );
        self.mihomo
            .http
            .put(addr.clone())
            .bearer_auth(&self.mihomo.secret)
            .json(&serde_json::json!({"name":node}))
            .send()
            .await?
            .error_for_status()?;
        let confirmed: Json = read().send().await?.error_for_status()?.json().await?;
        ensure!(confirmed["now"].as_str() == Some(node), "cannot confirm selected node");
        Ok(serde_json::json!({"group":group,"now":node,"revision":guard.revision}))
    }

    pub async fn apply_rules(&self, profile_id: &str, expected_revision: &str, rules: &[String]) -> Result<Change> {
        let mut guard = self.document.lock().await;
        self.require_current(&guard, profile_id, expected_revision)?;
        let active = render(&self.mihomo, &self.base, &guard.overlay, self.mixed_port).await;
        validate_additions(&active, rules)?;
        let id = Uuid::new_v4().to_string();
        let mut next = guard.clone();
        next.revision = Uuid::new_v4().to_string();
        next.undo = Some(Undo {
            id: id.clone(),
            overlay: guard.overlay.clone(),
        });
        next.overlay.splice(..0, rules.iter().cloned());
        ensure!(next.overlay.len() <= 2_000, "too many rules for this profile");
        self.publish(&guard, &next).await?;
        let revision = next.revision.clone();
        *guard = next;
        Ok(Change {
            revision,
            rollback_id: id,
        })
    }

    pub async fn rollback(&self, profile_id: &str, expected_revision: &str, rollback_id: &str) -> Result<String> {
        let mut guard = self.document.lock().await;
        self.require_current(&guard, profile_id, expected_revision)?;
        let undo = guard
            .undo
            .as_ref()
            .filter(|u| u.id == rollback_id)
            .context("stale rollback")?;
        let mut next = guard.clone();
        next.revision = Uuid::new_v4().to_string();
        next.overlay.clone_from(&undo.overlay);
        next.undo = None;
        self.publish(&guard, &next).await?;
        let revision = next.revision.clone();
        *guard = next;
        Ok(revision)
    }

    fn require_current(&self, doc: &Document, profile_id: &str, revision: &str) -> Result<()> {
        ensure!(self.usable(), "active state cannot be confirmed");
        ensure!(
            profile_id == self.profile_id && revision == doc.revision,
            "stale profile or revision"
        );
        Ok(())
    }

    async fn publish(&self, previous: &Document, next: &Document) -> Result<()> {
        let candidate = stage(&self.mihomo, &self.base, &next.overlay, self.mixed_port).await?;
        self.mihomo.validate(candidate.path()).await?;
        let old = stage(&self.mihomo, &self.base, &previous.overlay, self.mixed_port).await?;
        // On any unknown reload outcome, restore last-known-good state before any new mutation.
        if self.mihomo.activate(candidate.path(), &next.overlay).await.is_err()
            || save_document(&self.state_path, next).is_err()
        {
            if self.mihomo.activate(old.path(), &previous.overlay).await.is_err() {
                self.usable.store(false, Ordering::Release);
                bail!("active state cannot be confirmed");
            }
            bail!("candidate rejected; previous runtime restored");
        }
        Ok(())
    }
}
fn save_document(path: &Path, doc: &Document) -> Result<()> {
    let mut file = NamedTempFile::new_in(path.parent().context("missing state directory")?)?;
    serde_json::to_writer(&mut file, doc)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}
fn normalize_kind(kind: &str) -> String {
    kind.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}
fn parse_rule(s: &str) -> Option<(&str, &str, &str)> {
    let mut pieces = s.split(',');
    let (kind, value, target) = (pieces.next()?.trim(), pieces.next()?.trim(), pieces.next()?.trim());
    if kind.is_empty() || value.is_empty() || target.is_empty() || pieces.next().is_some() {
        return None;
    }
    Some((kind, value, target))
}
fn validate_additions(cfg: &Mapping, rules: &[String]) -> Result<()> {
    ensure!((1..=20).contains(&rules.len()), "invalid number of proposed rules");
    let groups = cfg
        .get("proxy-groups")
        .and_then(Value::as_sequence)
        .into_iter()
        .flatten()
        .filter_map(|group| group.get("name").and_then(Value::as_str));
    let targets = ["DIRECT", "REJECT"]
        .into_iter()
        .chain(groups)
        .collect::<std::collections::HashSet<_>>();
    let mut seen = std::collections::HashSet::new();
    for raw in cfg
        .get("rules")
        .and_then(Value::as_sequence)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        let mut pieces = raw.split(',');
        if let (Some(kind), Some(value)) = (pieces.next(), pieces.next()) {
            seen.insert((normalize_kind(kind.trim()), value.trim().to_ascii_lowercase()));
        }
    }
    for raw in rules {
        ensure!(raw.len() <= 640 && !raw.contains(['\r', '\n', '\0']), "invalid rule");
        let (kind, value, target) = parse_rule(raw).context("invalid rule")?;
        ensure!(
            matches!(kind, "DOMAIN" | "DOMAIN-SUFFIX" | "IP-CIDR" | "IP-CIDR6" | "DST-PORT")
                && targets.contains(target),
            "invalid rule kind or target"
        );
        ensure!(
            seen.insert((normalize_kind(kind), value.to_ascii_lowercase())),
            "rule matcher already exists"
        );
    }
    Ok(())
}

async fn stage(host: &MihomoHost, base: &Mapping, overlay: &[String], mixed: u16) -> Result<NamedTempFile> {
    let mapping = render(host, base, overlay, mixed).await;
    let mut file = NamedTempFile::new_in(&host.home)?;
    serde_yaml_ng::to_writer(&mut file, &mapping)?;
    file.as_file().sync_all()?;
    Ok(file)
}

async fn render(host: &MihomoHost, base: &Mapping, overlay: &[String], mixed: u16) -> Mapping {
    let mut base = base.clone();
    // These options are not exposed by the unprivileged headless shell. The source
    // YAML still belongs to the user and is not rewritten.
    for key in [
        "listeners",
        "external-controller",
        "external-controller-tls",
        "external-controller-unix",
        "external-controller-pipe",
        "external-controller-cors",
        "external-ui",
        "external-ui-url",
        "external-ui-name",
        "port",
        "socks-port",
        "mixed-port",
        "redir-port",
        "tproxy-port",
        "allow-lan",
        "bind-address",
        "secret",
        "tun",
        "authentication",
        "skip-auth-prefixes",
        "lan-allowed-ips",
        "lan-disallowed-ips",
    ] {
        base.remove(key);
    }
    if let Some(dns) = base.get_mut("dns").and_then(Value::as_mapping_mut) {
        dns.remove("listen");
    }
    if let Some(tls) = base.get_mut("tls").and_then(Value::as_mapping_mut) {
        tls.remove("certificate");
        tls.remove("private-key");
    }

    let mut profile_options = base
        .remove("profile")
        .and_then(|v| v.as_mapping().cloned())
        .unwrap_or_default();
    profile_options.insert("store-selected".into(), true.into());
    base.insert("profile".into(), profile_options.into());
    let chain = |uid: &str, data: ChainType| Arc::new(ChainItem { uid: uid.into(), data });
    let empty = |uid| chain(uid, ChainType::Merge(Mapping::new()));
    let profile = RenderProfile {
        config: base,
        profile_name: "headless-profile".into(),
        merge_item: empty("merge"),
        script_item: empty("script"),
        global_merge: empty("global-merge"),
        global_script: empty("global-script"),
        rules_item: chain(
            "managed-rules",
            ChainType::Rules(SeqMap {
                prepend: overlay.iter().cloned().map(Value::String).collect(),
                ..Default::default()
            }),
        ),
        proxies_item: chain("proxies", ChainType::Proxies(SeqMap::default())),
        groups_item: chain("groups", ChainType::Groups(SeqMap::default())),
    };
    let mut settings = Mapping::new();
    settings.insert("mixed-port".into(), Value::from(mixed));
    settings.insert(
        "external-controller".into(),
        format!("{}:{}", Ipv4Addr::LOCALHOST, host.port).into(),
    );
    settings.insert("secret".into(), host.secret.as_str().into());
    settings.insert("bind-address".into(), "127.0.0.1".into());
    settings.insert("allow-lan".into(), false.into());
    settings.insert("mode".into(), "rule".into());
    clash_verge_config_render::render(
        profile,
        RenderSettings {
            clash_config: settings,
            enable_tun: false,
            enable_builtin: false,
            socks_enabled: false,
            http_enabled: false,
            enable_external_controller: true,
            #[cfg(not(target_os = "windows"))]
            redir_enabled: false,
            #[cfg(target_os = "linux")]
            tproxy_enabled: false,
        },
        None,
        |_, _, _| async { (Err("headless profiles do not run extension scripts".to_owned()), vec![]) },
    )
    .await
    .config
}
