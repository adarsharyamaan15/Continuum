//! "Copy and open Claude Code": opens the user's own, unmodified `claude` in
//! Terminal, in the project folder, for the user to drive.
//!
//! Continuum never types into Claude Code, passes it a prompt, or reads its
//! output: the user pastes the handoff message themselves. Claude Code signs
//! in and bills however the user has set it up in their own shell. This is
//! the route Anthropic's documentation describes for products (users signing
//! in to the unmodified binary themselves); the automatic `claude -p` handoff
//! stays blocked in the adapter.

use std::path::{Path, PathBuf};

/// Wraps `text` in single quotes for a POSIX shell.
fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// The script Terminal runs. The only value it interpolates is the folder,
/// quoted. It deletes itself, changes to the folder, then starts `claude`
/// through the user's interactive login shell so `PATH` and sign-in match
/// what they get when they type `claude` themselves, and leaves that shell
/// open after Claude Code exits.
pub fn launcher_script(folder: &Path) -> String {
    let folder = shell_quote(&folder.display().to_string());
    format!(
        r#"#!/bin/sh
rm -f "$0"
cd {folder} || {{ echo "Continuum: couldn't open the project folder."; exit 1; }}
clear
echo "Continuum copied your handoff message. Paste it into Claude Code (Cmd+V) to continue."
echo "Continuum doesn't see or control this session. When you're done, go back to Continuum"
echo "and click \"I worked outside Continuum\" so it records what changed."
echo
exec "${{SHELL:-/bin/zsh}}" -l -i -c 'claude; exec "${{SHELL:-/bin/zsh}}" -l -i'
"#
    )
}

/// What to do by hand, for when Claude Code is missing or Terminal can't be
/// opened. The folder is quoted the same way as in the launcher.
pub fn manual_steps(folder: &Path) -> String {
    format!(
        "To continue by hand:\n\
         1. Copy the handoff message.\n\
         2. Open Terminal and run: cd {}\n\
         3. Run: claude  (if Claude Code asks you to sign in, follow its prompts)\n\
         4. Paste the message and press Return.",
        shell_quote(&folder.display().to_string())
    )
}

/// Why Claude Code couldn't be opened, followed by the manual steps.
fn failure(reason: &str, folder: &Path) -> String {
    format!("{reason}\n\n{}", manual_steps(folder))
}

/// Checks the folder and the CLI, then hands the launcher to `open`.
/// `claude` is the result of provider discovery (`None` when not found).
pub fn launch(
    folder: &Path,
    claude: Option<PathBuf>,
    open: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    if !folder.is_dir() {
        return Err(format!(
            "The project folder {} no longer exists.",
            folder.display()
        ));
    }
    if claude.is_none() {
        return Err(failure(
            "Claude Code isn't installed, or Continuum couldn't find it. Install it with Anthropic's \
             instructions (https://code.claude.com/docs/en/setup), then try again.",
            folder,
        ));
    }
    open(folder).map_err(|e| failure(&format!("Terminal couldn't be opened: {e}"), folder))
}

/// Opens Claude Code in Terminal in `folder`, using provider discovery
/// (which also searches Homebrew and other common install folders, since
/// apps started from Finder don't get the shell's `PATH`).
pub fn open_in_terminal(folder: &Path) -> Result<(), String> {
    launch(
        folder,
        continuum_agents::discovery::find_on_path("claude"),
        open_launcher,
    )
}

/// Writes the launcher to a private temporary file and opens it in Terminal.
#[cfg(target_os = "macos")]
fn open_launcher(folder: &Path) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    use std::time::{SystemTime, UNIX_EPOCH};

    let dir: PathBuf = std::env::temp_dir().join("continuum");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let path = dir.join(format!("open-claude-code-{stamp}.command"));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o700)
        .open(&path)
        .map_err(|e| e.to_string())?;
    file.write_all(launcher_script(folder).as_bytes())
        .map_err(|e| e.to_string())?;
    drop(file);
    let status = std::process::Command::new("/usr/bin/open")
        .args(["-a", "Terminal"])
        .arg(&path)
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        let _ = std::fs::remove_file(&path);
        Err(format!("`open` exited with {status}"))
    }
}

#[cfg(not(target_os = "macos"))]
fn open_launcher(_folder: &Path) -> Result<(), String> {
    Err("opening a terminal from Continuum is only supported on macOS so far".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_is_quoted_and_nothing_is_sent_to_claude() {
        let script = launcher_script(Path::new("/Users/me/it's a $(test) `dir`"));
        assert!(script.contains(r#"cd '/Users/me/it'\''s a $(test) `dir`' ||"#));
        // Claude Code starts with no prompt and no flags: the user drives it.
        assert!(script.contains("-c 'claude; exec"));
        assert!(!script.contains("claude -p"));
        assert!(script.starts_with("#!/bin/sh\nrm -f \"$0\"\n"));
    }

    #[test]
    fn the_script_runs_in_sh_with_the_folder_kept_literal() {
        let dir = tempfile::tempdir().unwrap();
        let odd = dir.path().join("a 'b' $(echo pwned)");
        std::fs::create_dir(&odd).unwrap();
        // Run from the `cd` up to the final exec, replaced with a pwd, so the
        // test neither deletes anything nor starts a shell.
        let script = launcher_script(&odd);
        let script = &script[script.find("\ncd ").unwrap()..script.find("\nexec ").unwrap() + 1];
        let out = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(format!("{script}pwd -P"))
            .output()
            .unwrap();
        let printed = String::from_utf8_lossy(&out.stdout);
        let canonical = odd.canonicalize().unwrap();
        assert!(
            printed
                .trim_end()
                .ends_with(&canonical.display().to_string()),
            "stdout {printed:?}, stderr {:?}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn a_missing_cli_never_opens_terminal_and_gives_quoted_manual_steps() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("My Project's \"files\"");
        std::fs::create_dir(&folder).unwrap();
        let err = launch(&folder, None, |_| panic!("must not open Terminal")).unwrap_err();
        assert!(err.contains("isn't installed"));
        let quoted = shell_quote(&folder.display().to_string());
        assert!(err.contains(&format!("cd {quoted}")));
        assert!(quoted.contains(r"'\''s"));
        assert!(err.contains("Paste the message"));
    }

    #[test]
    fn a_failed_terminal_launch_keeps_the_manual_steps() {
        let dir = tempfile::tempdir().unwrap();
        let err = launch(dir.path(), Some("/opt/homebrew/bin/claude".into()), |_| {
            Err("no Terminal".into())
        })
        .unwrap_err();
        assert!(err.starts_with("Terminal couldn't be opened: no Terminal"));
        assert!(err.contains("To continue by hand"));
    }

    #[test]
    fn the_launcher_gets_the_stored_folder_when_claude_is_found() {
        let dir = tempfile::tempdir().unwrap();
        let mut seen = None;
        launch(dir.path(), Some("/x/claude".into()), |f| {
            seen = Some(f.to_path_buf());
            Ok(())
        })
        .unwrap();
        assert_eq!(seen.as_deref(), Some(dir.path()));
        let gone = dir.path().join("deleted");
        assert!(launch(&gone, Some("/x/claude".into()), |_| panic!()).is_err());
    }

    #[test]
    fn manual_handoff_never_makes_claude_eligible_for_automatic_runs() {
        use continuum_agents::claude::ClaudeCodeAdapter;
        use continuum_core::capability::{
            evaluate, Assurance, AuthMethod, BillingAssurance, IntegrationStatus, OverageRisk,
            SecurityRequirements,
        };
        let caps = ClaudeCodeAdapter::capabilities();
        assert!(matches!(
            caps.integration,
            IntegrationStatus::Unconfirmed { .. }
        ));
        // Even with the best possible sign-in, automatic execution stays blocked.
        let signed_in = Assurance {
            auth: AuthMethod::Subscription {
                plan: Some("max".into()),
            },
            billing: BillingAssurance::SubscriptionVerified {
                how: "test".into(),
                overage: OverageRisk::NotDetected,
            },
            notes: vec![],
        };
        let e = evaluate(&caps, &signed_in, &SecurityRequirements::default());
        assert!(!e.is_eligible());
        assert!(e
            .blockers
            .iter()
            .any(|b| b.contains("integration not confirmed")));
    }
}
