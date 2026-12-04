#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod storage;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(storage::VaultState::default())
        .invoke_handler(tauri::generate_handler![
            storage::vault_choose,
            storage::vault_close,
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
        ])
        .run(tauri::generate_context!())
        .expect("failed to run Mypassword.");
}
