// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agents;
mod claude_code;
mod command_center;
mod commands;
mod desk;
mod resolver;
mod state;
mod validate;

use tauri::Manager;

fn main() {
    // Before anything else (and before any thread exists): an app opened
    // from Finder doesn't get the user's shell PATH, so `codex`/`claude`
    // and the `node` that Codex runs on wouldn't be found.
    #[cfg(target_os = "macos")]
    continuum_agents::discovery::adopt_login_shell_path();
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
            agents::acp_agents,
            agents::save_acp_agents,
            commands::list_projects,
            commands::create_project,
            commands::set_project_agent,
            commands::set_project_handoffs,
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
            command_center::command_center,
            command_center::seat_add,
            command_center::seat_update,
            command_center::seat_remove,
            command_center::role_save,
            command_center::role_delete,
            desk::desk_state,
            desk::desk_grant,
            desk::desk_set_access,
            desk::desk_revoke,
            desk::desk_grant_app,
            desk::desk_revoke_app,
            desk::desk_submit,
            desk::desk_reassign,
            desk::desk_team_submit,
            desk::desk_handoff,
            desk::desk_route_preview,
            desk::desk_team_cancel,
            desk::desk_team_resume,
            desk::desk_cancel,
            desk::desk_apply,
            desk::desk_discard,
            desk::desk_open,
        ])
        .run(tauri::generate_context!())
        .expect("failed to start Continuum");
}
