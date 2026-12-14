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

use clash_verge_ai::siwc::{AccountView, Catalog, OpenLocal, SignIn};
use std::{
    fs::{self, File, OpenOptions},
    io::Write as _,
    path::PathBuf,
    sync::Arc,
};

static CHATGPT: LazyLock<Arc<SignIn>> = LazyLock::new(|| Arc::new(SignIn::new(LocalStore)));
struct LocalStore;

fn directory() -> Result<PathBuf, AiError> {
    // Never include subscription credentials in exported profiles or sync backups.
    let dir = dirs::data_local_dir()
        .ok_or_else(AiError::unavailable)?
        .join(format!("{}.local-auth", crate::utils::dirs::APP_ID));
    fs::create_dir_all(&dir).map_err(|_| AiError::unavailable())?;
    if !fs::symlink_metadata(&dir).map_err(|_| AiError::unavailable())?.is_dir() {
        return Err(AiError::unavailable());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).map_err(|_| AiError::unavailable())?;
    }
    Ok(dir)
}

impl OpenLocal for LocalStore {
    fn open_browser(&self, url: &str) -> Result<(), AiError> {
        if !url.starts_with("https://auth.openai.com/api/accounts/authorize?") {
            return Err(AiError::invalid());
        }
        open::that(url).map_err(|_| AiError::unavailable())
    }
    fn lock(&self) -> Result<File, AiError> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(directory()?.join("account.lock"))
            .map_err(|_| AiError::unavailable())?;
        file.try_lock().map_err(|_| AiError::conflict())?;
        Ok(file)
    }
    fn load(&self) -> Result<Option<String>, AiError> {
        match fs::read_to_string(directory()?.join("accounts.enc")) {
            Ok(data) => crate::config::decrypt_data(&data)
                .map(Some)
                .map_err(|_| AiError::unavailable()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(AiError::unavailable()),
        }
    }
    fn save(&self, record: &str) -> Result<(), AiError> {
        let cipher = crate::config::encrypt_data(record).map_err(|_| AiError::unavailable())?;
        let dir = directory()?;
        let temp = dir.join(format!("{}.tmp", nanoid::nanoid!()));
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            opts.mode(0o600);
        }
        let mut file = opts.open(&temp).map_err(|_| AiError::unavailable())?;
        let written = file.write_all(cipher.as_bytes()).and_then(|()| file.sync_all());
        drop(file);
        if written
            .and_then(|()| fs::rename(&temp, dir.join("accounts.enc")))
            .is_err()
        {
            let _ = fs::remove_file(temp);
            return Err(AiError::unavailable());
        }
        Ok(())
    }
}

#[tauri::command]
#[specta::specta]
pub fn ai_chatgpt_accounts() -> Result<Vec<AccountView>, AiError> {
    CHATGPT.accounts()
}
#[tauri::command]
#[specta::specta]
pub async fn ai_chatgpt_connect(account_id: Option<String>) -> Result<Catalog, AiError> {
    ENGINE.invalidate_reviews();
    let result = CHATGPT.connect(account_id.as_deref()).await;
    ENGINE.invalidate_reviews();
    result
}
#[tauri::command]
#[specta::specta]
pub async fn ai_chatgpt_models(account_id: String) -> Result<Catalog, AiError> {
    CHATGPT.models(&account_id).await
}
#[tauri::command]
#[specta::specta]
pub async fn ai_chatgpt_select(account_id: String, model: String) -> Result<ProviderInfo, AiError> {
    CHATGPT.select(&ENGINE, &account_id, &model).await
}
#[tauri::command]
#[specta::specta]
pub async fn ai_chatgpt_disconnect(account_id: String) -> Result<(), AiError> {
    CHATGPT.disconnect(&ENGINE, &account_id).await
}
