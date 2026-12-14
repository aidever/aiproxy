use crate::{Web, profiles::Profiles};
use axum::{
    Json,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use clash_verge_ai::{
    AiError, Applied, ApplyRequest, Host, PreviewRequest, ProposeRequest, Reverted, RollbackRequest, Snapshot,
};
use clash_verge_core::ConfigService;
use serde::Serialize;
use std::sync::Arc;

pub(crate) struct AiHost(pub Arc<ConfigService>);

impl Host for AiHost {
    async fn snapshot(&self) -> Result<Snapshot, AiError> {
        let s = self.0.snapshot().await.map_err(|_| AiError::unavailable())?;
        Ok(Snapshot {
            profile_id: s.profile_id,
            revision: s.revision,
            config: s.config,
        })
    }

    async fn apply_rules(&self, profile_id: &str, revision: &str, rules: &[String]) -> Result<Applied, AiError> {
        let change = self
            .0
            .apply_rules(profile_id, revision, rules)
            .await
            .map_err(|error| map_core(&self.0, &error))?;
        Ok(Applied {
            revision: change.revision,
            rollback_id: change.rollback_id,
        })
    }

    async fn rollback(&self, profile_id: &str, revision: &str, rollback_id: &str) -> Result<Reverted, AiError> {
        let revision = self
            .0
            .rollback(profile_id, revision, rollback_id)
            .await
            .map_err(|error| map_core(&self.0, &error))?;
        Ok(Reverted { revision })
    }
}
/// The engine snapshots before the model call and again before registering
/// the proposal. Reacquire the active runtime for each call: no profile lock
/// or stale core handle survives across a remote model await.
struct ProposalHost(Arc<Profiles>);

impl Host for ProposalHost {
    async fn snapshot(&self) -> Result<Snapshot, AiError> {
        let running = self.0.runtime().await;
        let core = running.core.as_ref().ok_or_else(AiError::unavailable)?;
        AiHost(core.clone()).snapshot().await
    }

    async fn apply_rules(&self, _: &str, _: &str, _: &[String]) -> Result<Applied, AiError> {
        Err(AiError::rejected())
    }

    async fn rollback(&self, _: &str, _: &str, _: &str) -> Result<Reverted, AiError> {
        Err(AiError::rejected())
    }
}

fn map_core(core: &ConfigService, error: &anyhow::Error) -> AiError {
    if !core.usable() {
        AiError::unavailable()
    } else {
        match error.to_string().as_str() {
            "stale profile or revision" | "stale rollback" => AiError::conflict(),
            _ => AiError::rejected(),
        }
    }
}
fn respond<T: Serialize>(result: Result<T, AiError>) -> Response {
    let headers = [(header::CACHE_CONTROL, "no-store")];
    match result {
        Ok(data) => (headers, Json(data)).into_response(),
        Err(error) => {
            let status = match error.code.as_str() {
                "conflict" => StatusCode::CONFLICT,
                "unavailable" | "provider_unavailable" => StatusCode::SERVICE_UNAVAILABLE,
                "upstream_failed" => StatusCode::BAD_GATEWAY,
                "rejected" | "invalid_proposal" => StatusCode::UNPROCESSABLE_ENTITY,
                _ => StatusCode::BAD_REQUEST,
            };
            (status, headers, Json(error)).into_response()
        }
    }
}
pub(crate) async fn preview(State(web): State<Web>, Json(data): Json<PreviewRequest>) -> Response {
    let running = web.profiles.runtime().await;
    let Some(core) = &running.core else {
        return respond::<()>(Err(AiError::unavailable()));
    };
    respond(web.ai.preview(&AiHost(core.clone()), data).await)
}
pub(crate) async fn propose(State(web): State<Web>, Json(data): Json<ProposeRequest>) -> Response {
    respond(web.ai.propose(&ProposalHost(web.profiles), data).await)
}
pub(crate) async fn apply(State(web): State<Web>, Json(data): Json<ApplyRequest>) -> Response {
    let running = web.profiles.runtime().await;
    let Some(core) = &running.core else {
        return respond::<()>(Err(AiError::unavailable()));
    };
    respond(web.ai.apply(&AiHost(core.clone()), data).await)
}
pub(crate) async fn rollback(State(web): State<Web>, Json(data): Json<RollbackRequest>) -> Response {
    let running = web.profiles.runtime().await;
    let Some(core) = &running.core else {
        return respond::<()>(Err(AiError::unavailable()));
    };
    respond(web.ai.rollback(&AiHost(core.clone()), data).await)
}
