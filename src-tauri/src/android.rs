use serde::Deserialize;
use serde_json::Value;
use tauri::{Manager as _, State, plugin::PluginHandle};

mod ai;
mod profile;

struct AndroidVpn(PluginHandle<tauri::Wry>);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProfileImport {
    yaml: String,
    name: String,
}

#[tauri::command]
async fn android_vpn_status(vpn: State<'_, AndroidVpn>) -> Result<Value, String> {
    vpn.0
        .run_mobile_plugin_async("status", ())
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn android_vpn_start(webview: tauri::Webview, vpn: State<'_, AndroidVpn>) -> Result<Value, String> {
    vpn.0
        .run_mobile_plugin_with_webview_async(&webview, "start", ())
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn android_vpn_stop(vpn: State<'_, AndroidVpn>) -> Result<Value, String> {
    vpn.0
        .run_mobile_plugin_async("stop", ())
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn android_vpn_import(vpn: State<'_, AndroidVpn>, request: ProfileImport) -> Result<Value, String> {
    if request.yaml.trim().is_empty()
        || request.yaml.len() > 1_048_576
        || request.name.trim().is_empty()
        || request.name.chars().count() > 120
    {
        return Err("Select a non-empty YAML profile under 1 MiB.".into());
    }
    profile::validate_android_profile(&request.yaml)?;
    vpn.0
        .run_mobile_plugin_async(
            "importProfile",
            serde_json::json!({ "yaml": request.yaml, "name": request.name }),
        )
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn android_vpn_rules(vpn: State<'_, AndroidVpn>) -> Result<Value, String> {
    vpn.0
        .run_mobile_plugin_async("rules", ())
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn android_vpn_groups(vpn: State<'_, AndroidVpn>) -> Result<Value, String> {
    vpn.0
        .run_mobile_plugin_async("groups", ())
        .await
        .map_err(|error| error.to_string())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GroupSelection {
    group: String,
    member: String,
}

#[tauri::command]
async fn android_vpn_select(vpn: State<'_, AndroidVpn>, request: GroupSelection) -> Result<Value, String> {
    if request.group.is_empty()
        || request.member.is_empty()
        || request.group.len() > 1024
        || request.member.len() > 1024
    {
        return Err("Invalid proxy group or member.".into());
    }
    vpn.0
        .run_mobile_plugin_async(
            "select",
            serde_json::json!({ "group": request.group, "member": request.member }),
        )
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn android_vpn_profiles(vpn: State<'_, AndroidVpn>) -> Result<Value, String> {
    vpn.0
        .run_mobile_plugin_async("profiles", ())
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn android_vpn_activate(vpn: State<'_, AndroidVpn>, id: Option<String>) -> Result<Value, String> {
    vpn.0
        .run_mobile_plugin_async("selectProfile", serde_json::json!({ "id": id }))
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn android_vpn_remove(vpn: State<'_, AndroidVpn>, id: String) -> Result<Value, String> {
    vpn.0
        .run_mobile_plugin_async("removeProfile", serde_json::json!({ "id": id }))
        .await
        .map_err(|error| error.to_string())
}

#[derive(Deserialize)]
struct StoredSubscription {
    name: String,
    url: String,
}

#[tauri::command]
async fn android_vpn_subscribe(vpn: State<'_, AndroidVpn>, url: String) -> Result<Value, String> {
    save_subscription(&vpn, &url, None, None).await
}

#[tauri::command]
async fn android_vpn_refresh_subscription(vpn: State<'_, AndroidVpn>, id: String) -> Result<Value, String> {
    let source: StoredSubscription = vpn
        .0
        .run_mobile_plugin_async("readSubscription", serde_json::json!({ "id": id }))
        .await
        .map_err(|error| error.to_string())?;
    save_subscription(&vpn, &source.url, Some(&source.name), Some(&id)).await
}

async fn save_subscription(
    vpn: &AndroidVpn,
    input: &str,
    name: Option<&str>,
    id: Option<&str>,
) -> Result<Value, String> {
    let profile = profile::download(input, name).await?;
    vpn.0
        .run_mobile_plugin_async(
            "importProfile",
            serde_json::json!({
                "yaml": profile.yaml, "name": profile.name, "url": profile.url, "id": id,
            }),
        )
        .await
        .map_err(|error| error.to_string())
}

#[tauri::mobile_entry_point]
pub fn run() {
    let vpn = tauri::plugin::Builder::<tauri::Wry, ()>::new("android-vpn")
        .setup(|app, api| {
            let handle = api.register_android_plugin("cn.jingproxy.vpn", "AndroidVpnPlugin")?;
            app.manage(ai::AndroidAi::new(handle.clone()));
            app.manage(AndroidVpn(handle));
            Ok(())
        })
        .build();
    if let Err(error) = tauri::Builder::default()
        .plugin(vpn)
        .invoke_handler(tauri::generate_handler![
            android_vpn_status,
            android_vpn_start,
            android_vpn_stop,
            android_vpn_import,
            android_vpn_rules,
            android_vpn_groups,
            android_vpn_select,
            android_vpn_profiles,
            android_vpn_activate,
            android_vpn_remove,
            android_vpn_subscribe,
            android_vpn_refresh_subscription,
            ai::ai_preview,
            ai::ai_propose,
            ai::ai_apply,
            ai::ai_rollback,
            ai::ai_configure_provider
        ])
        .run(tauri::generate_context!())
    {
        panic!("Failed to launch Clash Verge Android: {error}");
    }
}
