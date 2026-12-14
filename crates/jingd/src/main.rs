use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse},
    routing::{get, post},
};
use fs2::FileExt;
use jing_rules::{RuleIntent, parse_local};
use serde::{Deserialize, Serialize};
use serde_json::{Value as JsonValue, json};
use serde_yaml::Value;
use std::{
    error::Error,
    fs,
    io::Write,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    process::{Child, Command},
    sync::Mutex,
};
use uuid::Uuid;

mod model;
type AnyError = Box<dyn Error + Send + Sync>;

#[derive(Clone, Serialize, Deserialize)]
struct Document {
    revision: u64,
    current: Value,
    previous: Option<Value>,
}

#[derive(Clone, Serialize)]
struct Preview {
    id: String,
    base: u64,
    before: Option<String>,
    after: String,
    intent: RuleIntent,
}

struct Pending {
    preview: Preview,
    next: Value,
    expires: Instant,
}

struct Work {
    doc: Document,
    pending: Option<Pending>,
    blocked: bool,
}

struct App {
    work: Mutex<Work>,
    engine: Engine,
    web_authority: String,
    model: Option<model::Model>,
}

struct Engine {
    bin: PathBuf,
    dir: PathBuf,
    endpoint: String,
    secret: String,
    client: reqwest::Client,
}

#[derive(Debug)]
struct ApiError(StatusCode, &'static str);
impl IntoResponse for ApiError {
    fn into_response(self) -> axum::response::Response {
        (self.0, Json(json!({"error": self.1}))).into_response()
    }
}
fn failure(status: StatusCode, msg: &'static str) -> ApiError {
    ApiError(status, msg)
}
fn conflict(msg: &'static str) -> ApiError {
    failure(StatusCode::CONFLICT, msg)
}

impl Engine {
    fn file(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    fn temp_config(&self, value: &Value) -> Result<tempfile::NamedTempFile, AnyError> {
        let mut file = tempfile::Builder::new()
            .suffix(".yaml")
            .tempfile_in(&self.dir)?;
        serde_yaml::to_writer(&mut file, value)?;
        file.as_file().sync_all()?;
        Ok(file)
    }

    fn command(&self, file: &Path) -> Command {
        let mut cmd = Command::new(&self.bin);
        cmd.arg("-d")
            .arg(&self.dir)
            .arg("-f")
            .arg(file)
            .env_clear()
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        cmd
    }

    async fn verify(&self, file: &Path) -> Result<(), AnyError> {
        let status = tokio::time::timeout(
            Duration::from_secs(10),
            self.command(file).arg("-t").status(),
        )
        .await??;
        if !status.success() {
            return Err("Mihomo refused configuration".into());
        }
        Ok(())
    }

    async fn reload(&self, file: &Path) -> Result<(), reqwest::Error> {
        self.client
            .put(format!("{}/configs?force=true", self.endpoint))
            .bearer_auth(&self.secret)
            .json(&json!({"path": file}))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    fn save(&self, value: &Document) -> Result<(), AnyError> {
        let mut file = tempfile::NamedTempFile::new_in(&self.dir)?;
        serde_json::to_writer(&mut file, value)?;
        file.flush()?;
        file.as_file().sync_all()?;
        file.persist(self.file("state.json"))?;
        // The rename is the commit point. A directory fsync is best effort on Unix.
        #[cfg(unix)]
        let _ = fs::File::open(&self.dir).and_then(|dir| dir.sync_all());
        Ok(())
    }

    async fn start(
        &self,
        value: &Value,
        mixed: u16,
    ) -> Result<(Child, tempfile::NamedTempFile), AnyError> {
        let file = self.temp_config(value)?;
        self.verify(file.path()).await?;
        // Refuse an already occupied data-plane port rather than using a foreign listener.
        drop(tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, mixed)).await?);
        let mut child = self.command(file.path()).spawn()?;
        for _ in 0..40 {
            if child.try_wait()?.is_some() {
                return Err("Mihomo exited during startup".into());
            }
            if self
                .client
                .get(format!("{}/version", self.endpoint))
                .bearer_auth(&self.secret)
                .send()
                .await
                .is_ok_and(|r| r.status().is_success())
                && tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, mixed))
                    .await
                    .is_ok()
            {
                return Ok((child, file));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let _ = child.kill().await;
        Err("Mihomo control API or HTTP/SOCKS listener did not become ready".into())
    }
}

fn normalize_config(
    config: &mut Value,
    controller: &str,
    mixed: u16,
    secret: &str,
) -> Result<(), AnyError> {
    let map = config.as_mapping_mut().ok_or("expected a YAML mapping")?;
    // Only a loopback HTTP/SOCKS listener. No TUN, external listener, DNS binding, or system proxy.
    for k in [
        "external-controller-unix",
        "external-controller-pipe",
        "external-controller-tls",
        "external-controller-cors",
        "external-ui",
        "external-ui-url",
        "listeners",
        "ports",
        "port",
        "socks-port",
        "redir-port",
        "tproxy-port",
        "tun",
        "dns",
        "profile",
    ] {
        map.remove(Value::String(k.into()));
    }
    map.insert("allow-lan".into(), false.into());
    map.insert("bind-address".into(), "127.0.0.1".into());
    map.insert("mixed-port".into(), mixed.into());
    map.insert("mode".into(), "rule".into());
    map.insert("external-controller".into(), controller.into());
    map.insert("secret".into(), secret.into());
    if config.get("rules").and_then(Value::as_sequence).is_none() {
        return Err("base YAML must contain a rules sequence".into());
    }
    Ok(())
}

fn policies(cfg: &Value) -> Vec<String> {
    let mut allowed = vec!["DIRECT".into(), "REJECT".into()];
    if let Some(groups) = cfg.get("proxy-groups").and_then(Value::as_sequence) {
        allowed.extend(
            groups
                .iter()
                .filter_map(|g| g.get("name")?.as_str())
                .map(str::to_owned),
        );
    }
    allowed.sort();
    allowed.dedup();
    allowed
}

fn browser_guard(app: &App, h: &HeaderMap) -> Result<(), ApiError> {
    let host_ok =
        h.get(header::HOST).and_then(|v| v.to_str().ok()) == Some(app.web_authority.as_str());
    if !host_ok {
        return Err(failure(StatusCode::FORBIDDEN, "请从本机地址打开工作台。"));
    }
    Ok(())
}

fn mutation_guard(app: &App, h: &HeaderMap) -> Result<(), ApiError> {
    browser_guard(app, h)?;
    let expected = format!("http://{}", app.web_authority);
    if h.get(header::ORIGIN).and_then(|v| v.to_str().ok()) != Some(expected.as_str()) {
        return Err(failure(StatusCode::FORBIDDEN, "请求并非来自当前工作台。"));
    }
    Ok(())
}

async fn page(State(app): State<Arc<App>>, h: HeaderMap) -> Result<impl IntoResponse, ApiError> {
    browser_guard(&app, &h)?;
    Ok((
        [
            (header::CACHE_CONTROL, "no-store"),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'",
            ),
        ],
        Html(include_str!("../../../web/index.html")),
    ))
}

async fn css() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        include_str!("../../../web/style.css"),
    )
}
async fn js() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../../../web/app.js"),
    )
}

async fn status(State(app): State<Arc<App>>, h: HeaderMap) -> Result<Json<JsonValue>, ApiError> {
    browser_guard(&app, &h)?;
    let work = app.work.lock().await;
    Ok(Json(public_state(&work, app.model.is_some())))
}

fn public_state(work: &Work, has_model: bool) -> JsonValue {
    json!({"revision": work.doc.revision, "can_undo": work.doc.previous.is_some(),
           "blocked": work.blocked, "policies": policies(&work.doc.current), "model": has_model})
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Prompt {
    text: String,
}
async fn preview(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Json(p): Json<Prompt>,
) -> Result<Json<Preview>, ApiError> {
    mutation_guard(&app, &h)?;
    let text = p.text.trim();
    if text.is_empty() || text.chars().count() > 500 {
        return Err(failure(
            StatusCode::BAD_REQUEST,
            "请用 1–500 字描述一条规则。",
        ));
    }
    let (base, allowed) = {
        let work = app.work.lock().await;
        if work.blocked {
            return Err(conflict("内核状态待恢复，请重启服务。"));
        }
        (work.doc.revision, policies(&work.doc.current))
    };
    let intent = if let Some(model) = &app.model {
        model.plan(text, &allowed).await.map_err(|_| {
            failure(
                StatusCode::BAD_GATEWAY,
                "模型未生成可验证的规则；未改动配置。",
            )
        })?
    } else {
        parse_local(text).map_err(|e| failure(StatusCode::BAD_REQUEST, e))?
    };
    let intent = intent
        .validate(&allowed)
        .map_err(|e| failure(StatusCode::BAD_REQUEST, e))?;
    let mut work = app.work.lock().await;
    if work.blocked || work.doc.revision != base {
        return Err(conflict("配置已变化，请重新生成预览。"));
    }
    let mut next = work.doc.current.clone();
    let rules = next
        .get_mut("rules")
        .and_then(Value::as_sequence_mut)
        .ok_or(conflict("配置没有规则列表。"))?;
    let old = rules
        .iter()
        .map(|v| v.as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()
        .ok_or(conflict("当前包含不受支持的规则结构。"))?;
    let index = intent.edit_index(&old).map_err(conflict)?;
    let after = intent.mihomo_rule();
    let before = index.map(|i| old[i].clone());
    if before.as_deref() == Some(&after) {
        return Err(conflict("配置已有完全相同的规则，无需再添加。"));
    }
    if let Some(i) = index {
        rules[i] = after.clone().into();
    } else {
        rules.insert(0, after.clone().into());
    }
    let file = app
        .engine
        .temp_config(&next)
        .map_err(|_| failure(StatusCode::INTERNAL_SERVER_ERROR, "无法创建临时配置。"))?;
    app.engine
        .verify(file.path())
        .await
        .map_err(|_| conflict("Mihomo 校验未通过，当前规则未修改。"))?;
    let preview = Preview {
        id: Uuid::new_v4().to_string(),
        base,
        before,
        after,
        intent,
    };
    work.pending = Some(Pending {
        preview: preview.clone(),
        next,
        expires: Instant::now() + Duration::from_secs(300),
    });
    Ok(Json(preview))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Apply {
    id: String,
    base: u64,
}

async fn apply(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Json(p): Json<Apply>,
) -> Result<Json<JsonValue>, ApiError> {
    mutation_guard(&app, &h)?;
    // Keep the transaction running even if the caller closes its window.
    tokio::spawn(async move {
        let mut work = app.work.lock().await;
        if work.blocked {
            return Err(conflict("内核状态待恢复，请重启服务。"));
        }
        let valid = work.pending.as_ref().is_some_and(|d| {
            d.preview.id == p.id
                && d.preview.base == p.base
                && p.base == work.doc.revision
                && Instant::now() < d.expires
        });
        if !valid {
            return Err(conflict("预览已过期或被替换，请重新预览。"));
        }
        let next = work.pending.take().expect("validated pending preview").next;
        let previous = Some(work.doc.current.clone());
        publish(&app.engine, &mut work, next, previous).await?;
        Ok(Json(public_state(&work, app.model.is_some())))
    })
    .await
    .map_err(|_| failure(StatusCode::INTERNAL_SERVER_ERROR, "应用任务异常。"))?
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Undo {
    base: u64,
}

async fn undo(
    State(app): State<Arc<App>>,
    h: HeaderMap,
    Json(p): Json<Undo>,
) -> Result<Json<JsonValue>, ApiError> {
    mutation_guard(&app, &h)?;
    tokio::spawn(async move {
        let mut work = app.work.lock().await;
        if work.blocked || p.base != work.doc.revision {
            return Err(conflict("版本已变或内核待恢复，请刷新状态。"));
        }
        let old = work
            .doc
            .previous
            .clone()
            .ok_or(conflict("没有可撤销的版本。"))?;
        publish(&app.engine, &mut work, old, None).await?;
        Ok(Json(public_state(&work, app.model.is_some())))
    })
    .await
    .map_err(|_| failure(StatusCode::INTERNAL_SERVER_ERROR, "撤销任务异常。"))?
}

async fn publish(
    engine: &Engine,
    work: &mut Work,
    current: Value,
    previous: Option<Value>,
) -> Result<(), ApiError> {
    let revision = work
        .doc
        .revision
        .checked_add(1)
        .ok_or(conflict("版本号已满。"))?;
    let next = Document {
        revision,
        current,
        previous,
    };
    let candidate = engine
        .temp_config(&next.current)
        .map_err(|_| failure(StatusCode::INTERNAL_SERVER_ERROR, "无法为发布创建配置。"))?;
    let previous = engine
        .temp_config(&work.doc.current)
        .map_err(|_| failure(StatusCode::INTERNAL_SERVER_ERROR, "无法为恢复创建配置。"))?;
    engine
        .verify(candidate.path())
        .await
        .map_err(|_| conflict("候选配置未通过内核校验；当前版本未修改。"))?;

    if engine.reload(candidate.path()).await.is_err() {
        // A timeout could mean the receiver applied the change after our request was
        // abandoned. Do not claim that a second racing reload restored the old version.
        return Err(block_writes(work));
    }
    if engine.save(&next).is_err() {
        if engine.reload(previous.path()).await.is_err() {
            return Err(block_writes(work));
        }
        return Err(failure(
            StatusCode::SERVICE_UNAVAILABLE,
            "保存失败，内核已恢复到上次提交的版本。",
        ));
    }
    work.doc = next;
    work.pending = None;
    Ok(())
}

fn block_writes(work: &mut Work) -> ApiError {
    work.blocked = true;
    work.pending = None;
    failure(
        StatusCode::SERVICE_UNAVAILABLE,
        "无法确认内核状态。已暂停修改；重启后从已保存版本恢复。",
    )
}

fn decode_base(body: &str) -> Result<Value, AnyError> {
    let base = reqwest::Url::parse("https://local.invalid/base.yaml")?;
    let document = clash_verge_subscription::decode_subscription(&base, &HeaderMap::new(), body)
        .map_err(|_| "base must be Clash YAML with proxies or proxy-providers")?;
    serde_yaml::from_str(document.body).map_err(|_| "base configuration is not valid YAML".into())
}

fn arg_port(name: &str, default: u16) -> Result<u16, AnyError> {
    let port = std::env::var(name)
        .ok()
        .map_or(Ok(default), |p| p.parse::<u16>())?;
    if port < 1024 {
        return Err(format!("{name} must be an unprivileged port").into());
    }
    Ok(port)
}

#[tokio::main]
async fn main() -> Result<(), AnyError> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 3 {
        eprintln!(
            "Usage: jingd /absolute/path/to/mihomo path/to/trusted-base.yaml path/to/private-state-dir"
        );
        std::process::exit(2);
    }
    let web = arg_port("JING_WEB_PORT", 18680)?;
    let control = arg_port("JING_CONTROL_PORT", 18681)?;
    let mixed = arg_port("JING_MIXED_PORT", 18682)?;
    if web == control || web == mixed || control == mixed {
        return Err("ports must be distinct".into());
    }

    let dir = PathBuf::from(&args[2]);
    if !dir.exists() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&dir)?;
        }
        #[cfg(not(unix))]
        fs::create_dir_all(&dir)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if fs::symlink_metadata(&dir)?.permissions().mode() & 0o077 != 0 {
            return Err("state directory permissions must be 0700".into());
        }
    }
    let dir = dir.canonicalize()?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("lock"))?;
    FileExt::try_lock_exclusive(&lock)
        .map_err(|_| "another instance is using the state directory")?;
    let controller = format!("127.0.0.1:{control}");
    let secret = Uuid::new_v4().to_string();
    let engine = Engine {
        bin: PathBuf::from(&args[0]).canonicalize()?,
        dir,
        endpoint: format!("http://{controller}"),
        secret,
        client: reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(3))
            .redirect(reqwest::redirect::Policy::none())
            .build()?,
    };
    let mut doc = match fs::read(engine.file("state.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|_| "saved configuration could not be decoded")?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Document {
            revision: 0,
            current: decode_base(&fs::read_to_string(&args[1])?)?,
            previous: None,
        },
        Err(e) => return Err(e.into()),
    };
    normalize_config(&mut doc.current, &controller, mixed, &engine.secret)?;
    if let Some(previous) = doc.previous.as_mut() {
        normalize_config(previous, &controller, mixed, &engine.secret)?;
    }
    let model = model::Model::from_env()?;
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, web)).await?;
    let (mut child, _active_config) = engine.start(&doc.current, mixed).await?;
    engine.save(&doc)?;
    let app = Arc::new(App {
        work: Mutex::new(Work {
            doc,
            pending: None,
            blocked: false,
        }),
        engine,
        web_authority: format!("127.0.0.1:{web}"),
        model,
    });
    let router = Router::new()
        .route("/", get(page))
        .route("/style.css", get(css))
        .route("/app.js", get(js))
        .route("/api/status", get(status))
        .route("/api/preview", post(preview))
        .route("/api/apply", post(apply))
        .route("/api/undo", post(undo))
        .layer(DefaultBodyLimit::max(8192))
        .with_state(app);
    println!("径工作台: http://127.0.0.1:{web}；HTTP/SOCKS: 127.0.0.1:{mixed}");
    tokio::select! {
        status = child.wait() => Err(format!("Mihomo stopped: {}", status?).into()),
        result = axum::serve(listener, router).with_graceful_shutdown(shutdown()) => {
            let _ = child.kill().await;
            Ok(result?)
        },
    }
}

async fn shutdown() {
    #[cfg(unix)]
    if let Ok(mut sigterm) =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
    {
        tokio::select! { _ = sigterm.recv() => (), _ = tokio::signal::ctrl_c() => () };
        return;
    }
    let _ = tokio::signal::ctrl_c().await;
}
