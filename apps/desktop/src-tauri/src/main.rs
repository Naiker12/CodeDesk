#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// Copyright (c) 2026 Naiker Codes
// SPDX-License-Identifier: AGPL-3.0-only

mod lan_bridge;
mod local_viewer;
mod notifications;
mod p2p_status;
mod storage;
use codedesk_infra_storage::Storage;
use tauri::Manager;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .map_err(|e| format!("No se pudo resolver app_data_dir: {e}"))?;
            std::fs::create_dir_all(&data_dir)
                .map_err(|e| format!("No se pudo crear carpeta de datos: {e}"))?;
            let db = Storage::open(&data_dir.join("codedesk.sqlite"))?;
            let windows_notifications = db
                .get_setting("windows_notifications")
                .ok()
                .flatten()
                .as_deref()
                != Some("false");
            app.manage(storage::LocalStorage::new(db));
            app.manage(lan_bridge::LanState::new(
                data_dir.join("lan-rendezvous.sqlite"),
            ));
            app.manage(local_viewer::ViewerProcess::with_config(
                data_dir.join("device.key"),
                windows_notifications,
            ));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            local_viewer::list_monitors,
            local_viewer::check_peer_presence,
            local_viewer::pick_file,
            local_viewer::pick_folder,
            local_viewer::open_local_viewer,
            local_viewer::start_p2p_host,
            local_viewer::connect_p2p_peer,
            local_viewer::get_p2p_status,
            local_viewer::set_windows_notifications,
            local_viewer::notify_windows,
            local_viewer::stop_p2p_processes,
            local_viewer::stop_all_for_update,
            lan_bridge::get_lan_urls,
            lan_bridge::get_lan_info,
            lan_bridge::start_lan_server,
            lan_bridge::stop_lan_server,
            lan_bridge::update_lan_meta,
            lan_bridge::allow_lan_firewall,
            storage::db_list_contacts,
            storage::db_upsert_contact,
            storage::db_delete_contact,
            storage::db_list_history,
            storage::db_record_history,
            storage::db_list_audit,
            storage::db_get_setting,
            storage::db_set_setting
        ])
        .run(tauri::generate_context!())
        .expect("No se pudo iniciar CodeDesk");
}
