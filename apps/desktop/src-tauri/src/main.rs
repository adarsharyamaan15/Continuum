// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agents;
mod chat;
mod claude_code;
mod command_center;
mod commands;
mod desk;
mod memory;
mod points;
mod preview;
mod remote;
mod resolver;
mod skills;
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
            let remote = state.remote.clone();
            app.manage(state);
            // Telegram reconnects by itself if it was set up.
            tauri::async_runtime::spawn(async move { remote.resume().await });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::agents_status,
            agents::acp_agents,
            agents::save_acp_agents,
            commands::list_projects,
            commands::list_archived_projects,
            commands::set_project_archived,
            commands::create_project,
            chat::app_settings,
            chat::set_projects_root,
            chat::stack_catalog,
            chat::start_chat,
            chat::project_add_inputs,
            chat::reveal_project,
            skills::skill_catalog,
            skills::project_skills,
            skills::set_project_skill,
            skills::save_custom_skill,
            skills::delete_custom_skill,
            points::restore_points,
            points::restore_changes,
            points::restore_patch,
            points::restore_plan,
            points::restore_to,
            preview::preview_start,
            preview::preview_stop,
            preview::preview_status,
            preview::preview_open_in_browser,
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
            command_center::team_suggest,
            command_center::team_setup,
            command_center::models_catalog,
            command_center::seat_model,
            memory::memory_list,
            memory::memory_add,
            memory::memory_update,
            memory::memory_delete,
            memory::memory_import,
            memory::token_stats,
            remote::remote_status,
            remote::remote_connect,
            remote::remote_new_code,
            remote::remote_options,
            remote::remote_disconnect,
            remote::remote_open,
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
        .build(tauri::generate_context!())
        .expect("failed to start Continuum")
        .run(|_app, event| {
            // Dev servers started for previews stop with the app.
            if let tauri::RunEvent::Exit = event {
                preview::stop_all();
            }
        });
}
