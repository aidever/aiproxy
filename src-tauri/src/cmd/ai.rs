use crate::config::ai::Desktop;
use clash_verge_ai::{
    AiError, Applied, ApplyRequest, Engine, Preview, PreviewRequest, Proposal, ProposeRequest, ProviderConfig,
    ProviderInfo, Reverted, RollbackRequest,
};
use std::sync::LazyLock;

static ENGINE: LazyLock<Engine> = LazyLock::new(Engine::from_env);

#[tauri::command]
#[specta::specta]
pub async fn ai_preview(request: PreviewRequest) -> Result<Preview, AiError> {
    ENGINE.preview(&Desktop, request).await
}

#[tauri::command]
#[specta::specta]
pub async fn ai_propose(request: ProposeRequest) -> Result<Proposal, AiError> {
    ENGINE.propose(&Desktop, request).await
}

#[tauri::command]
#[specta::specta]
pub async fn ai_apply(request: ApplyRequest) -> Result<Applied, AiError> {
    ENGINE.apply(&Desktop, request).await
}

#[tauri::command]
#[specta::specta]
pub async fn ai_rollback(request: RollbackRequest) -> Result<Reverted, AiError> {
    ENGINE.rollback(&Desktop, request).await
}

#[tauri::command]
#[specta::specta]
pub fn ai_configure_provider(request: ProviderConfig) -> Result<ProviderInfo, AiError> {
    ENGINE.configure_provider(request)
}
