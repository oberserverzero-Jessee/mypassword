#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod storage;
#[cfg(windows)]
mod veracrypt;
#[cfg(windows)]
mod mounts;
#[cfg(windows)]
mod external;

use tauri::{Emitter, Manager};

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri::plugin::Builder::<tauri::Wry>::new("local-navigation")
            .on_navigation(|_, url| {
                url.scheme() == "tauri"
                    || (matches!(url.scheme(), "http" | "https") && url.host_str() == Some("tauri.localhost"))
                    || (cfg!(debug_assertions) && url.scheme() == "http"
                        && matches!(url.host_str(), Some("127.0.0.1" | "localhost"))
                        && url.port() == Some(1430))
            }).build())
        .setup(|app| {
            let main = app.get_webview_window("main").expect("missing main webview");
            main.with_webview(|webview| {
                use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings4;
                use windows_core::Interface;
                unsafe {
                    let settings = webview.controller().CoreWebView2()
                        .expect("WebView2 unavailable").Settings().expect("WebView2 settings unavailable");
                    let settings4: ICoreWebView2Settings4 = settings.cast()
                        .expect("WebView2 cannot disable password saving");
                    settings4.SetIsPasswordAutosaveEnabled(false)
                        .expect("cannot disable password saving");
                    settings4.SetIsGeneralAutofillEnabled(false)
                        .expect("cannot disable autofill");
                }
            })?;
            Ok(())
        })
        .manage(storage::VaultState::default())
        .invoke_handler(tauri::generate_handler![
            storage::settings_get,
            storage::settings_bootstrap_status,
            storage::settings_initialize,
            storage::settings_save,
            storage::settings_pick_program,
            storage::settings_pick_container,
            storage::vault_open,
            storage::vault_close,
            storage::vault_unmount_pending,
            storage::vault_pending_status,
            storage::vault_retry_unmount,
            storage::vault_abandon_pending,
            storage::vault_scan,
            storage::vault_read_layout,
            storage::vault_write_layout,
            storage::vault_read_record,
            storage::vault_write_record,
            storage::vault_move_record,
            storage::vault_create_record,
            storage::vault_backup_record,
            storage::vault_delete_record,
            storage::vault_write_export,
            storage::vault_pick_csv,
            storage::vault_open_url,
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if storage::session_active(&window.app_handle().state::<storage::VaultState>()) {
                    api.prevent_close();
                    let _ = window.emit("mypassword-close-requested", ());
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("failed to run Mypassword.");
}
