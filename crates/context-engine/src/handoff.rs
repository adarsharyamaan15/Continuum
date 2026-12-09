//! Guided handoff: the message a user pastes into the Claude (or ChatGPT)
//! app so it can pick up a project exactly where it stands. This route needs
//! no automation of those apps at all.

use continuum_core::MemoryNote;
use std::fmt::Write as _;

pub struct HandoffInput<'a> {
    pub project_name: &'a str,
    pub folder: &'a str,
    /// Most recent first.
    pub recent_requests: &'a [(String, String)],
    pub memory: &'a [MemoryNote],
    pub changed_files: &'a [String],
}

pub fn guided_handoff_text(input: &HandoffInput<'_>) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "I'm continuing my project \"{}\" with you. Here is where it stands, prepared by Continuum from my local project memory.",
        input.project_name
    );
    let _ = writeln!(out, "\nProject folder on my computer: {}", input.folder);
    if !input.recent_requests.is_empty() {
        let _ = writeln!(out, "\n## Recent work (newest first)");
        for (request, status) in input.recent_requests {
            let _ = writeln!(out, "- {request} [{status}]");
        }
    }
    if !input.changed_files.is_empty() {
        let _ = writeln!(out, "\n## Files changed recently");
        for path in input.changed_files {
            let _ = writeln!(out, "- {path}");
        }
    }
    if !input.memory.is_empty() {
        let _ = writeln!(out, "\n## Project memory");
        for note in input.memory {
            let _ = writeln!(
                out,
                "\n### {} ({})\n{}",
                note.title,
                note.kind,
                note.body.trim()
            );
        }
    }
    let _ = writeln!(
        out,
        "\n## What I need from you\nRead the above, tell me in two or three sentences what you understand the current state to be, then wait for my next request. Don't redo work that is already done."
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn includes_requests_files_and_memory() {
        let memory = vec![MemoryNote {
            kind: "task_summary".into(),
            title: "Navbar".into(),
            body: "Built the navbar.".into(),
        }];
        let text = guided_handoff_text(&HandoffInput {
            project_name: "Shop",
            folder: "/Users/me/shop",
            recent_requests: &[("Add a navbar".into(), "completed".into())],
            memory: &memory,
            changed_files: &["src/nav.tsx".into()],
        });
        for needle in [
            "\"Shop\"",
            "Add a navbar [completed]",
            "src/nav.tsx",
            "Built the navbar.",
            "Don't redo",
        ] {
            assert!(text.contains(needle), "missing {needle}");
        }
    }
}
