//! User-selected, installed ACP adapters. Saving takes effect on next app launch.
use crate::state::AppState;
use continuum_agents::acp::AcpConfig;
use std::{collections::HashSet, path::Path};
use tauri::State;

pub fn load(data_dir: &Path) -> Result<Vec<AcpConfig>, String> {
    let path = data_dir.join("acp-agents.json");
    if !path.exists() {
        return Ok(vec![]);
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if bytes.len() > 128 * 1024 {
        return Err("ACP settings are too large".into());
    }
    let configs: Vec<AcpConfig> = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    validate(&configs)?;
    Ok(configs)
}
fn validate(configs: &[AcpConfig]) -> Result<(), String> {
    if configs.len() > 16 {
        return Err("At most 16 ACP adapters can be configured".into());
    }
    let mut ids = HashSet::new();
    for config in configs {
        config.validate()?;
        if !ids.insert(&config.id) {
            return Err(format!("Duplicate ACP agent ID: {}", config.id));
        }
    }
    Ok(())
}
#[tauri::command]
pub fn acp_agents(state: State<'_, AppState>) -> Result<Vec<AcpConfig>, String> {
    load(&state.data_dir)
}

#[tauri::command]
pub fn save_acp_agents(state: State<'_, AppState>, configs: Vec<AcpConfig>) -> Result<(), String> {
    validate(&configs)?;
    let bytes = serde_json::to_vec_pretty(&configs).map_err(|e| e.to_string())?;
    if bytes.len() > 128 * 1024 {
        return Err("ACP settings are too large".into());
    }
    let temporary = state.data_dir.join(format!(
        "acp-agents-{}.tmp",
        continuum_core::generate_id("config")
    ));
    std::fs::write(&temporary, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(temporary, state.data_dir.join("acp-agents.json")).map_err(|e| e.to_string())
}
