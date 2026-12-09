//! Input validation for every IPC command. The window is trusted code, but
//! anything that crosses the IPC boundary is still checked: a compromised or
//! buggy frontend must not be able to point agents at system folders, read
//! arbitrary files, or exhaust memory.

use std::path::{Path, PathBuf};

pub const MAX_REQUEST_CHARS: usize = 50_000;
pub const MAX_NOTE_CHARS: usize = 20_000;
pub const MAX_NAME_CHARS: usize = 200;
pub const MAX_EXPORT_BYTES: u64 = 1024 * 1024 * 1024;
pub const MAX_IMPORT_SELECTION: usize = 500;
pub const AGENT_CHOICES: &[&str] = &["auto", "codex", "claude-code"];

/// Folders agents must never be pointed at (canonical paths, macOS layout).
const FORBIDDEN_ROOTS: &[&str] = &[
    "/System",
    "/Library",
    "/Applications",
    "/usr",
    "/bin",
    "/sbin",
    "/opt",
    "/private/etc",
    "/private/var/db",
    "/private/var/root",
    "/dev",
    "/cores",
];

pub fn agent_choice(agent: &str) -> Result<String, String> {
    if AGENT_CHOICES.contains(&agent) {
        Ok(agent.to_owned())
    } else {
        Err(format!("Unknown agent `{agent}`."))
    }
}

/// Trims and length-checks free text. `required` rejects empty input.
pub fn text(label: &str, value: &str, max_chars: usize, required: bool) -> Result<String, String> {
    let value = value.trim();
    if required && value.is_empty() {
        return Err(format!("{label} is empty."));
    }
    if value.chars().count() > max_chars {
        return Err(format!(
            "{label} is too long (maximum {max_chars} characters)."
        ));
    }
    Ok(value.to_owned())
}

/// A folder that may become a project: exists, writable, and not the disk
/// root, a system folder, the home folder itself (or above it), the user's
/// Library, or Continuum's own data folder.
pub fn project_folder(
    root: &str,
    home: Option<&Path>,
    app_data: Option<&Path>,
) -> Result<PathBuf, String> {
    let path = PathBuf::from(root.trim())
        .canonicalize()
        .map_err(|_| format!("Folder not found: {root}"))?;
    if !path.is_dir() {
        return Err(format!("Not a folder: {root}"));
    }
    let refuse = || {
        Err(format!(
            "For safety, agents can't work in {}. Pick or create a project folder.",
            path.display()
        ))
    };
    if path.parent().is_none() {
        return refuse();
    }
    if FORBIDDEN_ROOTS.iter().any(|f| path.starts_with(f)) {
        return refuse();
    }
    if path == Path::new("/Users") || path == Path::new("/Volumes") || path == Path::new("/private")
    {
        return refuse();
    }
    if let Some(home) = home.and_then(|h| h.canonicalize().ok()) {
        if home.starts_with(&path) || path.starts_with(home.join("Library")) {
            return refuse();
        }
    }
    if let Some(data) = app_data.and_then(|d| d.canonicalize().ok()) {
        if path.starts_with(&data) {
            return refuse();
        }
    }
    let readonly = std::fs::metadata(&path)
        .map(|m| m.permissions().readonly())
        .unwrap_or(true);
    if readonly {
        return Err(format!("{} is read-only.", path.display()));
    }
    Ok(path)
}

/// A ChatGPT/Claude export chosen by the user: a `.zip` or `.json` file of
/// reasonable size.
pub fn export_file(path: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(path)
        .canonicalize()
        .map_err(|_| "Export file not found.".to_owned())?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if ext != "zip" && ext != "json" {
        return Err(
            "Choose the .zip or conversations.json from your ChatGPT or Claude export.".into(),
        );
    }
    let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("That is not a file.".into());
    }
    if meta.len() > MAX_EXPORT_BYTES {
        return Err("That export is larger than 1 GB.".into());
    }
    Ok(path)
}

pub fn import_selection(indices: &[usize], available: usize) -> Result<Vec<usize>, String> {
    let mut chosen: Vec<usize> = indices.to_vec();
    chosen.sort_unstable();
    chosen.dedup();
    if chosen.is_empty() {
        return Err("Pick at least one conversation to import.".into());
    }
    if chosen.len() > MAX_IMPORT_SELECTION {
        return Err(format!(
            "Pick at most {MAX_IMPORT_SELECTION} conversations at a time."
        ));
    }
    if chosen.iter().any(|&i| i >= available) {
        return Err("The selection doesn't match the export file.".into());
    }
    Ok(chosen)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_dangerous_project_folders() {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        for bad in ["/", "/System", "/usr/local", "/Users", "/Applications"] {
            assert!(
                project_folder(bad, home.as_deref(), None).is_err(),
                "{bad} accepted"
            );
        }
        if let Some(home) = &home {
            assert!(project_folder(&home.display().to_string(), Some(home), None).is_err());
            let lib = home.join("Library");
            if lib.exists() {
                assert!(project_folder(&lib.display().to_string(), Some(home), None).is_err());
            }
        }
        assert!(project_folder("/definitely/not/here", home.as_deref(), None).is_err());
    }

    #[test]
    fn accepts_an_ordinary_writable_folder_and_refuses_the_app_data_folder() {
        let dir = tempfile::tempdir().expect("tmp");
        let project = dir.path().join("shop");
        std::fs::create_dir_all(&project).expect("mkdir");
        assert!(project_folder(&project.display().to_string(), None, None).is_ok());
        assert!(project_folder(&project.display().to_string(), None, Some(dir.path())).is_err());
    }

    #[test]
    fn validates_text_agent_and_selection() {
        assert!(text("Request", "  ", 10, true).is_err());
        assert!(text("Request", &"x".repeat(11), 10, true).is_err());
        assert_eq!(text("Request", " hi ", 10, true).expect("ok"), "hi");
        assert!(agent_choice("codex").is_ok());
        assert!(agent_choice("rm -rf").is_err());
        assert_eq!(import_selection(&[2, 0, 2], 3).expect("ok"), vec![0, 2]);
        assert!(import_selection(&[3], 3).is_err());
        assert!(import_selection(&[], 3).is_err());
    }

    #[test]
    fn export_file_must_be_zip_or_json() {
        let dir = tempfile::tempdir().expect("tmp");
        let txt = dir.path().join("notes.txt");
        std::fs::write(&txt, "x").expect("write");
        assert!(export_file(&txt.display().to_string()).is_err());
        let json = dir.path().join("conversations.json");
        std::fs::write(&json, "[]").expect("write");
        assert!(export_file(&json.display().to_string()).is_ok());
    }
}
