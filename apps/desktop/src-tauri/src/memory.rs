//! The MEMORY drawer: the universal memory every agent shares.
//!
//! Agents add notes with a `REMEMBER:` section in their final message (see
//! `continuum_core::memory`); here the user browses, searches, adds, edits,
//! pins and deletes them. A note applies everywhere (`global`) or to one
//! project.

use crate::state::AppState;
use continuum_core::memory::{KINDS, MAX_NOTE_CHARS};
use continuum_core::ProjectId;
use continuum_storage::{MemoryEntry, MemoryQuery, MAX_MEMORIES};
use serde::Serialize;
use tauri::{Emitter, State};

type CmdResult<T> = Result<T, String>;

/// Tells the window the memory changed.
pub const MEMORY_EVENT: &str = "continuum-memory";

fn text<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn notify(state: &AppState) {
    let _ = state.app.emit(MEMORY_EVENT, ());
}

/// `global`, or a project that exists.
fn check_scope(state: &AppState, scope: &str) -> CmdResult<String> {
    if scope == "global" {
        return Ok("global".into());
    }
    state
        .store
        .project(&ProjectId::new(scope))
        .map(|p| p.id.to_string())
        .map_err(|_| "That project no longer exists.".to_owned())
}

/// The kinds a user can give a note.
fn check_kind(kind: &str) -> CmdResult<String> {
    if KINDS[..4].contains(&kind) {
        Ok(kind.to_owned())
    } else {
        Err("A note is a preference, decision, fact or lesson.".into())
    }
}

#[derive(Serialize)]
pub struct MemoryView {
    entries: Vec<MemoryEntry>,
    /// Notes that apply everywhere, and to the project asked about.
    global: usize,
    project: usize,
    max: usize,
}

/// Notes for the drawer. `scope`: `global`, a project id, or none for all;
/// `project_id` is the open project (for the counts).
#[tauri::command]
pub fn memory_list(
    state: State<'_, AppState>,
    query: Option<String>,
    scope: Option<String>,
    project_id: Option<String>,
) -> CmdResult<MemoryView> {
    let query = query
        .map(|q| crate::validate::text("Search", &q, 200, false))
        .transpose()?
        .filter(|q| !q.is_empty());
    let entries = state
        .store
        .memories(MemoryQuery {
            text: query.as_deref(),
            scope: scope.as_deref(),
            limit: 300,
        })
        .map_err(text)?;
    let (global, project) = state
        .store
        .memory_counts(project_id.as_deref())
        .map_err(text)?;
    Ok(MemoryView {
        entries,
        global,
        project,
        max: MAX_MEMORIES,
    })
}

/// Adds a note of the user's own.
#[tauri::command]
pub fn memory_add(
    state: State<'_, AppState>,
    text_input: String,
    kind: String,
    scope: String,
) -> CmdResult<MemoryEntry> {
    let note = crate::validate::text("The note", &text_input, MAX_NOTE_CHARS, true)?;
    let kind = check_kind(&kind)?;
    let scope = check_scope(&state, &scope)?;
    let added = state
        .store
        .remember(&scope, &kind, &note, "you")
        .map_err(text)?;
    notify(&state);
    state
        .store
        .memory_entry(added.id)
        .map_err(text)?
        .ok_or_else(|| "The note vanished.".to_owned())
}

#[tauri::command]
pub fn memory_update(
    state: State<'_, AppState>,
    id: i64,
    text_input: String,
    kind: String,
    pinned: bool,
    scope: String,
) -> CmdResult<bool> {
    let note = crate::validate::text("The note", &text_input, MAX_NOTE_CHARS, true)?;
    let kind = check_kind(&kind).or_else(|e| {
        if kind == "summary" {
            Ok(kind.clone())
        } else {
            Err(e)
        }
    })?;
    let scope = check_scope(&state, &scope)?;
    let changed = state
        .store
        .update_memory_entry(id, &kind, &note, pinned, &scope)
        .map_err(text)?;
    notify(&state);
    Ok(changed)
}

#[tauri::command]
pub fn memory_delete(state: State<'_, AppState>, id: i64) -> CmdResult<bool> {
    let deleted = state.store.delete_memory_entry(id).map_err(text)?;
    notify(&state);
    Ok(deleted)
}

// ---------------------------------------------------------------- import

/// The most files read in one import, the largest file, and the most notes.
const MAX_IMPORT_FILES: usize = 300;
const MAX_IMPORT_FILE_BYTES: u64 = 20 * 1024 * 1024;
const MAX_IMPORT_NOTES: usize = 2_000;
/// Folders never walked into.
const SKIP_DIRS: &[&str] = &[
    "node_modules",
    ".git",
    "target",
    "dist",
    "build",
    ".next",
    ".venv",
    "__pycache__",
];
/// Read as plain text.
const TEXT_TYPES: &[&str] = &[
    "md", "markdown", "mdx", "txt", "text", "rst", "org", "adoc", "csv", "tsv", "yaml", "yml",
    "toml", "ini", "conf", "log", "xml", "json", "jsonl", "js", "jsx", "ts", "tsx", "py", "rs",
    "go", "java", "kt", "swift", "rb", "php", "c", "h", "cpp", "hpp", "cs", "sh", "sql", "css",
    "scss", "vue", "svelte",
];
/// Converted to text with macOS's `textutil`.
const CONVERTED_TYPES: &[&str] = &[
    "rtf",
    "rtfd",
    "doc",
    "docx",
    "odt",
    "html",
    "htm",
    "webarchive",
    "wordml",
];

#[derive(Default, Serialize)]
pub struct ImportReport {
    /// Files read.
    files: usize,
    /// Notes added, and notes that matched one already remembered.
    added: usize,
    merged: usize,
    /// Chat conversations read from ChatGPT or Claude exports.
    conversations: usize,
    /// Files left out, with why (at most 20 listed).
    skipped: Vec<String>,
}

/// Every file to import under `paths` (folders are walked; links, hidden
/// files and build folders are skipped).
fn collect_files(paths: &[String], report: &mut ImportReport) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let mut stack: Vec<(std::path::PathBuf, usize)> = paths
        .iter()
        .map(|p| (std::path::PathBuf::from(p), 0))
        .collect();
    while let Some((path, depth)) = stack.pop() {
        if out.len() >= MAX_IMPORT_FILES {
            report
                .skipped
                .push(format!("Stopped at {MAX_IMPORT_FILES} files."));
            break;
        }
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if meta.file_type().is_symlink() || (depth > 0 && name.starts_with('.')) {
            continue;
        }
        if meta.is_dir() {
            if depth >= 6 || SKIP_DIRS.contains(&name.as_str()) {
                continue;
            }
            if let Ok(entries) = std::fs::read_dir(&path) {
                let mut children: Vec<_> = entries.flatten().map(|e| e.path()).collect();
                children.sort();
                for c in children.into_iter().rev() {
                    stack.push((c, depth + 1));
                }
            }
        } else if meta.is_file() {
            if meta.len() > MAX_IMPORT_FILE_BYTES {
                report.skipped.push(format!("{name}: larger than 20 MB"));
            } else {
                out.push(path);
            }
        }
    }
    out
}

/// A file's text: read directly, converted with `textutil`, or (PDF) read
/// with PDFKit. `None` for types Continuum can't read.
async fn file_text(path: &std::path::Path) -> Option<String> {
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    if TEXT_TYPES.contains(&ext.as_str()) {
        return std::fs::read(path)
            .ok()
            .map(|b| String::from_utf8_lossy(&b).into_owned());
    }
    let mut command = if ext == "pdf" {
        let mut c = tokio::process::Command::new("/usr/bin/osascript");
        c.args([
            "-l",
            "JavaScript",
            "-e",
            "ObjC.import('PDFKit'); function run(argv) { const d = $.PDFDocument.alloc.initWithURL($.NSURL.fileURLWithPath(argv[0])); return d.isNil() ? '' : ObjC.unwrap(d.string); }",
        ]);
        c
    } else if CONVERTED_TYPES.contains(&ext.as_str()) {
        let mut c = tokio::process::Command::new("/usr/bin/textutil");
        c.args(["-convert", "txt", "-stdout"]);
        c
    } else {
        return None;
    };
    command.arg(path).kill_on_drop(true);
    let output = tokio::time::timeout(std::time::Duration::from_secs(30), command.output())
        .await
        .ok()?
        .ok()?;
    (output.status.success() && !output.stdout.is_empty())
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Imports files and folders into the universal memory: documents become
/// reference notes (labelled with the file name and heading), things the
/// user says about themselves become preferences and facts, and ChatGPT
/// or Claude chat exports (`conversations.json` or the export `.zip`) give
/// the user's own statements from every conversation. Secrets are
/// redacted and duplicates merged as with any note.
#[tauri::command]
pub async fn memory_import(
    state: State<'_, AppState>,
    paths: Vec<String>,
    scope: String,
) -> CmdResult<ImportReport> {
    if paths.is_empty() || paths.len() > 100 {
        return Err("Pick between 1 and 100 files or folders.".into());
    }
    let scope = check_scope(&state, &scope)?;
    let project = (scope != "global").then_some(scope.as_str());
    let mut report = ImportReport::default();
    let files = collect_files(&paths, &mut report);
    let mut notes = 0usize;
    let mut save = |kind: &str, text: &str, source: &str, report: &mut ImportReport| -> bool {
        if notes >= MAX_IMPORT_NOTES {
            return false;
        }
        let target = if kind == "reference" {
            scope.clone()
        } else {
            continuum_core::memory::scope_for(kind, project)
        };
        match state.store.remember(&target, kind, text, source) {
            Ok(r) if r.merged => report.merged += 1,
            Ok(_) => report.added += 1,
            Err(_) => return true,
        }
        notes += 1;
        true
    };
    for path in files {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let source = format!("import · {name}");
        // Chat exports first: only the user's own words are kept.
        if ext == "zip" || ext == "json" {
            let p = path.clone();
            let chats =
                tokio::task::spawn_blocking(move || continuum_context::import::read_export(&p))
                    .await
                    .ok()
                    .and_then(Result::ok);
            if let Some(conversations) = chats.filter(|c| !c.is_empty()) {
                report.files += 1;
                report.conversations += conversations.len();
                for c in conversations {
                    let said: String = c
                        .messages
                        .iter()
                        .filter(|m| m.role == "user")
                        .map(|m| m.text.as_str())
                        .collect::<Vec<_>>()
                        .join("\n");
                    for n in continuum_core::memory::personal_statements(&said) {
                        save(
                            &n.kind,
                            &n.text,
                            &format!("import · {}", c.source.label()),
                            &mut report,
                        );
                    }
                }
                continue;
            }
            if ext == "zip" {
                report
                    .skipped
                    .push(format!("{name}: not a ChatGPT or Claude export"));
                continue;
            }
        }
        let Some(text) = file_text(&path).await else {
            if report.skipped.len() < 20 {
                report.skipped.push(format!("{name}: can't read this type"));
            }
            continue;
        };
        report.files += 1;
        for n in continuum_core::memory::personal_statements(&text) {
            save(&n.kind, &n.text, &source, &mut report);
        }
        for chunk in continuum_core::memory::document_chunks(&name, &text) {
            if !save("reference", &chunk, &source, &mut report) {
                report
                    .skipped
                    .push(format!("Stopped at {MAX_IMPORT_NOTES} notes."));
                break;
            }
        }
    }
    report.skipped.truncate(20);
    notify(&state);
    Ok(report)
}

/// What the token minimizer has done and learned, for the MEMORY drawer.
#[tauri::command]
pub fn token_stats(state: State<'_, AppState>) -> CmdResult<serde_json::Value> {
    let model = state.desk.token_model();
    let agent = |id: &str| {
        let e = model.estimator(id);
        serde_json::json!({
            "runs": e.samples,
            "chars_per_token": (1.0 / e.per_char() * 10.0).round() / 10.0,
        })
    };
    Ok(serde_json::json!({
        "stats": model.stats,
        "codex": agent("codex"),
        "claude": agent("claude-code"),
        "notes_judged": model.utility.samples,
        "notes_used": model.utility.positives,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_walk_folders_but_skip_links_hidden_and_build_output() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("notes/deep")).unwrap();
        std::fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
        std::fs::write(root.join("notes/a.md"), "# A").unwrap();
        std::fs::write(root.join("notes/deep/b.txt"), "b").unwrap();
        std::fs::write(root.join("notes/.secret"), "x").unwrap();
        std::fs::write(root.join("node_modules/pkg/index.js"), "x").unwrap();
        std::os::unix::fs::symlink(root.join("notes/a.md"), root.join("notes/link.md")).unwrap();
        let mut report = ImportReport::default();
        let files = collect_files(&[root.to_string_lossy().into_owned()], &mut report);
        let names: Vec<String> = files
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["a.md", "b.txt"]);
    }

    #[tokio::test]
    async fn plain_text_files_are_read_and_unknown_types_are_not() {
        let dir = tempfile::tempdir().unwrap();
        let md = dir.path().join("brand.md");
        std::fs::write(&md, "# Voice\n\nCalm and warm.").unwrap();
        assert_eq!(
            file_text(&md).await.as_deref(),
            Some("# Voice\n\nCalm and warm.")
        );
        let bin = dir.path().join("photo.heic");
        std::fs::write(&bin, [0u8, 1, 2]).unwrap();
        assert!(file_text(&bin).await.is_none());
    }

    #[test]
    fn kinds_users_can_pick() {
        for k in ["preference", "decision", "fact", "lesson"] {
            assert_eq!(check_kind(k).as_deref(), Ok(k));
        }
        assert!(check_kind("summary").is_err());
        assert!(check_kind("<script>").is_err());
    }
}
