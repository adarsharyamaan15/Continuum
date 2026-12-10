// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod claude_code;
mod commands;
mod resolver;
mod state;
mod validate;

use tauri::Manager;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let state = state::AppState::open(app.handle().clone(), &data_dir)?;
            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::agents_status,
            commands::list_projects,
            commands::create_project,
            commands::set_project_agent,
            commands::project_detail,
            commands::send_message,
            commands::resume_task,
            commands::cancel_task,
            commands::answer_approval,
            commands::preview_import,
            commands::import_chats,
            commands::add_note,
            commands::delete_memory,
            commands::set_memory_shared,
            commands::handoff_text,
            commands::open_claude_code,
            commands::sync_external_changes,
        ])
        .run(tauri::generate_context!())
        .expect("failed to start Continuum");
}
