mod ai;
mod profiles;

use anyhow::{Context, Result, ensure};
use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::{Next, from_fn_with_state},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use clash_verge_core::Options;
use serde_json::{Value, json};
use std::{net::Ipv4Addr, path::PathBuf, sync::Arc};
use tower_http::services::{ServeDir, ServeFile};

#[derive(Clone)]
struct Web {
    profiles: Arc<profiles::Profiles>,
    authority: HeaderValue,
    origin: HeaderValue,
    ai: Arc<clash_verge_ai::Engine>,
}

fn json_error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({"code":code,"message":message}))).into_response()
}

async fn localhost_only(State(web): State<Web>, request: Request, next: Next) -> Response {
    // Binding loopback does not prevent DNS rebinding. The authority and mutation
    // origin are checked without CORS or permissive native command forwarding.
    let wrong_host = request.headers().get(header::HOST) != Some(&web.authority);
    let mutating = !matches!(*request.method(), axum::http::Method::GET | axum::http::Method::HEAD);
    let wrong_origin = mutating && request.headers().get(header::ORIGIN) != Some(&web.origin);
    if wrong_host || wrong_origin {
        return json_error(
            StatusCode::FORBIDDEN,
            "local_only",
            "Open the workbench using its localhost address",
        );
    }
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    response
        .headers_mut()
        .insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    response
        .headers_mut()
        .insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    if mutating {
        response
            .headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    response
}

async fn status(State(web): State<Web>) -> Response {
    let state = web.profiles.runtime().await;
    let Some(core) = &state.core else {
        return no_core();
    };
    runtime_response(core.status().await)
}
async fn rules(State(web): State<Web>) -> Response {
    let state = web.profiles.runtime().await;
    let Some(core) = &state.core else {
        return no_core();
    };
    runtime_response(core.runtime_view("rules").await)
}

async fn selectors(State(web): State<Web>) -> Response {
    let state = web.profiles.runtime().await;
    let Some(core) = &state.core else {
        return no_core();
    };
    runtime_response(core.selectors().await)
}
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PickNode {
    profile_id: String,
    revision: String,
    group: String,
    node: String,
}
async fn select_proxy(State(web): State<Web>, Json(select): Json<PickNode>) -> Response {
    let state = web.profiles.runtime().await;
    let Some(core) = &state.core else {
        return no_core();
    };
    match core
        .select_proxy(&select.profile_id, &select.revision, &select.group, &select.node)
        .await
    {
        Ok(value) => runtime_response(Ok(value)),
        Err(error) if error.to_string() == "stale profile or revision" => {
            json_error(StatusCode::CONFLICT, "conflict", "Refresh before switching this proxy")
        }
        Err(_) => json_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "selection_unconfirmed",
            "The selected node is unavailable or its state could not be confirmed",
        ),
    }
}
fn no_core() -> Response {
    json_error(
        StatusCode::SERVICE_UNAVAILABLE,
        "core_unavailable",
        "The active core cannot be confirmed",
    )
}
fn runtime_response(result: Result<Value>) -> Response {
    match result {
        Ok(data) => ([(header::CACHE_CONTROL, "no-store")], Json(data)).into_response(),
        Err(_) => json_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "core_unavailable",
            "The active core cannot be confirmed",
        ),
    }
}
async fn unavailable_route() -> Response {
    json_error(
        StatusCode::NOT_FOUND,
        "unknown_api",
        "This API is not available on the headless server",
    )
}

struct Cli {
    mihomo: PathBuf,
    profile: PathBuf,
    state: PathBuf,
    web: PathBuf,
    web_port: u16,
    control_port: u16,
    mixed_port: u16,
}
fn port(var: &str, default: u16) -> Result<u16> {
    let Some(value) = std::env::var_os(var) else {
        return Ok(default);
    };
    let port: u16 = value.to_str().context("port is not UTF-8")?.parse()?;
    ensure!(port != 0, "port must not be zero");
    Ok(port)
}
fn args() -> Result<Cli> {
    let mut args = std::env::args_os().skip(1);
    let usage = "usage: clash-verge-headless <mihomo> <profile.yaml> <state-dir> <headless-web-dist>";
    let (mihomo, profile, state, web) = (
        args.next().context(usage)?.into(),
        args.next().context(usage)?.into(),
        args.next().context(usage)?.into(),
        args.next().context(usage)?.into(),
    );
    ensure!(args.next().is_none(), usage);
    let (web_port, control_port, mixed_port) = (
        port("VERGE_WEB_PORT", 18680)?,
        port("VERGE_CONTROL_PORT", 18681)?,
        port("VERGE_MIXED_PORT", 18682)?,
    );
    ensure!(
        web_port != control_port && web_port != mixed_port && control_port != mixed_port,
        "loopback ports must be distinct"
    );
    Ok(Cli {
        mihomo,
        profile,
        state,
        web,
        web_port,
        control_port,
        mixed_port,
    })
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = args()?;
    let index = cli.web.join("headless.html");
    ensure!(
        index.is_file(),
        "build the existing Web frontend with vite --mode headless first"
    );
    // Claim the web address before starting the proxy core.
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, cli.web_port)).await?;
    for port in [cli.control_port, cli.mixed_port] {
        let _reservation = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .context("core loopback port is already occupied")?;
    }
    let profiles = Arc::new(
        profiles::Profiles::open(Options {
            mihomo: cli.mihomo,
            profile: cli.profile,
            state: cli.state,
            control_port: cli.control_port,
            mixed_port: cli.mixed_port,
        })
        .await?,
    );
    let authority = format!("127.0.0.1:{}", cli.web_port);
    let origin = format!("http://{authority}");
    let web = Web {
        profiles,
        authority: authority.parse()?,
        origin: origin.parse()?,
        ai: Arc::new(clash_verge_ai::Engine::from_env()),
    };
    let app = Router::new()
        .route("/api/profiles", get(profiles::list))
        .route("/api/profiles/import", post(profiles::import))
        .route("/api/profiles/switch", post(profiles::switch))
        .route("/api/runtime/status", get(status))
        .route("/api/runtime/rules", get(rules))
        .route("/api/runtime/selectors", get(selectors))
        .route("/api/runtime/selectors/select", post(select_proxy))
        .route("/api/ai/preview", post(ai::preview))
        .route("/api/ai/propose", post(ai::propose))
        .route("/api/ai/apply", post(ai::apply))
        .route("/api/ai/rollback", post(ai::rollback))
        .route("/api/{*tail}", axum::routing::any(unavailable_route))
        .route_service("/", ServeFile::new(index.clone()))
        .route_service("/rules", ServeFile::new(index.clone()))
        .route_service("/profile", ServeFile::new(index.clone()))
        .route_service("/proxies", ServeFile::new(index))
        .fallback_service(ServeDir::new(cli.web))
        .with_state(web.clone())
        .layer(from_fn_with_state(web, localhost_only));
    println!(
        "Clash Verge rules: {origin}/rules; explicit HTTP/SOCKS 127.0.0.1:{}",
        cli.mixed_port
    );
    axum::serve(listener, app).with_graceful_shutdown(shutdown()).await?;
    Ok(())
}

async fn shutdown() {
    #[cfg(unix)]
    {
        if let Ok(mut terminate) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            tokio::select! { _ = tokio::signal::ctrl_c()=>{}, _ = terminate.recv()=>{} }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}
