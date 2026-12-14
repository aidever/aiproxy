use crate::{Web, json_error};
use anyhow::{Context, Result, bail, ensure};
use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use clash_verge_core::{ConfigService, Options};
use clash_verge_profile::{IProfiles, PrfItem};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs::{File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::sync::{RwLock, RwLockReadGuard};
use uuid::Uuid;
const LIMIT: usize = 1024 * 1024;
const INITIAL: &str = "initial";

pub(crate) struct Profiles {
    initial: Options,
    path: PathBuf,
    _lock: File,
    store: RwLock<Running>,
}
pub(crate) struct Running {
    pub(crate) core: Option<Arc<ConfigService>>,
    list: IProfiles,
}

impl Profiles {
    pub(crate) async fn open(initial: Options) -> Result<Self> {
        let path = private_dir(&initial.state.join("catalog"))?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.join("lock"))?;
        lock.try_lock()
            .map_err(|_| anyhow::anyhow!("profile catalog is already in use"))?;
        let catalog = path.join("profiles.yaml");
        let list: IProfiles = if catalog.exists() {
            serde_yaml_ng::from_reader(File::open(&catalog)?)?
        } else {
            IProfiles {
                current: Some(INITIAL.into()),
                items: Some(vec![PrfItem {
                    uid: Some(INITIAL.into()),
                    name: Some("Startup profile".into()),
                    itype: Some("local".into()),
                    ..Default::default()
                }]),
            }
        };
        let mut this = Self {
            initial,
            path,
            _lock: lock,
            store: RwLock::new(Running { core: None, list }),
        };
        let active = this
            .store
            .get_mut()
            .list
            .current
            .as_deref()
            .unwrap_or(INITIAL)
            .to_string();
        let core = ConfigService::start(this.options(&active)?).await?;
        this.store.get_mut().core = Some(core);
        Ok(this)
    }
    fn options(&self, uid: &str) -> Result<Options> {
        let mut opts = self.initial.clone();
        if uid != INITIAL {
            ensure!(Uuid::parse_str(uid).is_ok(), "invalid profile id");
            let dir = self.path.join(uid);
            opts.profile = dir.join("source.yaml");
            opts.state = dir.join("state");
        }
        Ok(opts)
    }
    pub(crate) async fn runtime(&self) -> RwLockReadGuard<'_, Running> {
        self.store.read().await
    }
    fn save(&self, list: &IProfiles) -> Result<()> {
        let mut output = tempfile::NamedTempFile::new_in(&self.path)?;
        serde_yaml_ng::to_writer(&mut output, list)?;
        output.as_file().sync_all()?;
        output.persist(self.path.join("profiles.yaml"))?;
        Ok(())
    }
    fn view(list: &IProfiles) -> Value {
        let entries = list
            .items
            .iter()
            .flatten()
            .map(|item| {
                json!({
                    "id": item.uid, "name": item.name, "type": item.itype,
                })
            })
            .collect::<Vec<_>>();
        json!({"activeId": list.current, "profiles": entries})
    }
    async fn add(&self, input: Import) -> Result<Value> {
        let name = input.name.trim();
        ensure!(
            !name.is_empty() && name.chars().count() <= 100 && !name.chars().any(char::is_control),
            "Profile name must be between 1 and 100 characters"
        );
        let (body, kind) = match (input.yaml, input.subscription_url) {
            (Some(yaml), None) => (yaml, "local"),
            (None, Some(url)) => (download(&url).await?, "remote"),
            _ => bail!("Provide either YAML or a subscription URL"),
        };
        ensure!(
            !body.trim().is_empty() && body.len() <= LIMIT,
            "Profile is empty or exceeds 1 MiB"
        );
        let _: serde_yaml_ng::Mapping = serde_yaml_ng::from_str(&body).context("Unrecognized YAML mapping")?;
        let mut running = self.store.write().await;
        let mut list = running.list.clone();
        let items = list.items.get_or_insert_default();
        ensure!(items.len() < 64, "Profile catalog is full");
        let id = Uuid::new_v4().to_string();
        let dir = private_dir(&self.path.join(&id))?;
        let mut output = tempfile::NamedTempFile::new_in(&dir)?;
        output.write_all(body.as_bytes())?;
        output.as_file().sync_all()?;
        output.persist(dir.join("source.yaml"))?;
        items.push(PrfItem {
            uid: Some(id.into()),
            name: Some(name.into()),
            itype: Some(kind.into()),
            file: Some("source.yaml".into()),
            ..Default::default()
        });
        self.save(&list)?;
        running.list = list;
        Ok(Self::view(&running.list))
    }
    async fn switch(&self, input: Switch) -> Result<Value> {
        let mut running = self.store.write().await;
        let old = running.list.current.as_deref().unwrap_or(INITIAL).to_string();
        ensure!(old == input.expected_active_id, "profile switch conflict");
        ensure!(
            running
                .list
                .items
                .iter()
                .flatten()
                .any(|item| item.uid.as_deref() == Some(input.id.as_str())),
            "profile is not available"
        );
        if old == input.id && running.core.is_some() {
            return Ok(Self::view(&running.list));
        }
        let opts = self.options(&input.id)?;
        let previous = self.options(&old)?;
        let mut next = running.list.clone();
        next.current = Some(input.id.into());
        if let Some(core) = running.core.take() {
            core.stop().await?;
            drop(core);
        }
        let swap = async {
            let core = ConfigService::start(opts).await?;
            core.renew_revision().await?;
            self.save(&next)?;
            Ok::<_, anyhow::Error>(core)
        }
        .await;
        match swap {
            Ok(core) => {
                running.core = Some(core);
                running.list = next;
                Ok(Self::view(&running.list))
            }
            Err(_) => {
                running.core = ConfigService::start(previous).await.ok();
                if running.core.is_none() {
                    bail!("proxy unavailable after rejected profile");
                }
                bail!("profile rejected; previous profile restored");
            }
        }
    }
}

fn private_dir(path: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(path)?;
    ensure!(
        !std::fs::symlink_metadata(path)?.file_type().is_symlink(),
        "catalog requires an ordinary directory"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(std::fs::canonicalize(path)?)
}

async fn download(raw: &str) -> Result<String> {
    // Subscription URLs are never persisted or returned to the browser or AI.
    // Import is explicit and one-time; do not forward a token through redirects.
    let url = reqwest::Url::parse(raw.trim()).context("Invalid subscription URL")?;
    ensure!(
        url.scheme() == "https"
            && url.host_str().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none(),
        "Use an HTTPS subscription link"
    );
    let mut res = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(12))
        .build()?
        .get(url.clone())
        .header(reqwest::header::USER_AGENT, "clash-verge-headless")
        .send()
        .await?;
    ensure!(
        res.status().is_success(),
        "Subscription server did not return a profile"
    );
    ensure!(
        res.content_length().is_none_or(|n| n <= LIMIT as u64),
        "Subscription exceeds 1 MiB"
    );
    let headers = res.headers().clone();
    let mut bytes = Vec::new();
    while let Some(chunk) = res.chunk().await? {
        ensure!(bytes.len() + chunk.len() <= LIMIT, "Subscription exceeds 1 MiB");
        bytes.extend_from_slice(&chunk);
    }
    let body = std::str::from_utf8(&bytes)?;
    let decoded = clash_verge_subscription::decode_subscription(&url, &headers, body)?;
    Ok(decoded.body.to_owned())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Import {
    name: String,
    yaml: Option<String>,
    subscription_url: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Switch {
    id: String,
    expected_active_id: String,
}

pub(crate) async fn list(State(web): State<Web>) -> Response {
    let running = web.profiles.runtime().await;
    ([("cache-control", "no-store")], Json(Profiles::view(&running.list))).into_response()
}
pub(crate) async fn import(State(web): State<Web>, Json(input): Json<Import>) -> Response {
    match web.profiles.add(input).await {
        Ok(data) => Json(data).into_response(),
        Err(_) => json_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_profile",
            "Could not import. Check YAML or use a direct HTTPS subscription link under 1 MiB.",
        ),
    }
}
pub(crate) async fn switch(State(web): State<Web>, Json(input): Json<Switch>) -> Response {
    // The transaction finishes even if the browser is closed while switching.
    match tokio::spawn(async move { web.profiles.switch(input).await }).await {
        Ok(Ok(data)) => Json(data).into_response(),
        Ok(Err(e)) if e.to_string() == "profile switch conflict" => json_error(
            StatusCode::CONFLICT,
            "conflict",
            "The active profile changed. Refresh before switching.",
        ),
        Ok(Err(e)) if e.to_string() == "profile rejected; previous profile restored" => json_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "profile_rejected",
            "Mihomo rejected this profile. The previous profile is still active.",
        ),
        _ => json_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "profile_unavailable",
            "The proxy could not switch. Refresh to check the active profile.",
        ),
    }
}
