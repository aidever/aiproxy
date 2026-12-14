use serde::Deserialize;
use serde_json::Value;
use tauri::{Manager as _, State, plugin::PluginHandle};

struct AndroidVpn(PluginHandle<tauri::Wry>);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProfileImport {
    yaml: String,
}

#[tauri::command]
async fn android_vpn_status(vpn: State<'_, AndroidVpn>) -> Result<Value, String> {
    vpn.0.run_mobile_plugin_async("status", ()).await.map_err(|error| error.to_string())
}

#[tauri::command]
async fn android_vpn_start(webview: tauri::Webview, vpn: State<'_, AndroidVpn>) -> Result<Value, String> {
    vpn.0.run_mobile_plugin_with_webview_async(&webview, "start", ()).await.map_err(|error| error.to_string())
}

#[tauri::command]
async fn android_vpn_stop(vpn: State<'_, AndroidVpn>) -> Result<Value, String> {
    vpn.0.run_mobile_plugin_async("stop", ()).await.map_err(|error| error.to_string())
}

#[tauri::command]
async fn android_vpn_import(vpn: State<'_, AndroidVpn>, request: ProfileImport) -> Result<Value, String> {
    if request.yaml.trim().is_empty() || request.yaml.len() > 1_048_576 {
        return Err("Select a non-empty YAML profile under 1 MiB.".into());
    }
    vpn.0.run_mobile_plugin_async("importProfile", serde_json::json!({ "yaml": request.yaml })).await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn android_vpn_reset(vpn: State<'_, AndroidVpn>) -> Result<Value, String> {
    vpn.0.run_mobile_plugin_async("resetProfile", ()).await.map_err(|error| error.to_string())
}

#[tauri::mobile_entry_point]
pub fn run() {
    let vpn = tauri::plugin::Builder::<tauri::Wry, ()>::new("android-vpn")
        .setup(|app, api| {
            let handle = api.register_android_plugin("cn.jingproxy.vpn", "AndroidVpnPlugin")?;
            app.manage(AndroidVpn(handle));
            Ok(())
        })
        .build();
    if let Err(error) = tauri::Builder::default()
        .plugin(vpn)
        .invoke_handler(tauri::generate_handler![
            android_vpn_status, android_vpn_start, android_vpn_stop, android_vpn_import, android_vpn_reset
        ])
        .run(tauri::generate_context!())
    {
        panic!("Failed to launch Clash Verge Android: {error}");
    }
}
