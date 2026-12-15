//! Restore points: "UNDO TO HERE" and "CHANGES" after each agent turn.
//!
//! Continuum keeps its own Git repository for each project *outside* the
//! project (`<app-data>/restore/<project-id>.git`), with the project folder
//! as the work tree. Recording a point never writes to the project and
//! never reads or changes a `.git` of the user's: commits are built from a
//! temporary index (`GIT_INDEX_FILE`), the same technique ADR 0006 uses for
//! worktree bases. Git runs with the user's global and system config off,
//! no hooks, no signing and a fixed author.
//!
//! What a point holds: every file Git would add (the project's `.gitignore`
//! is honored, and [`DEFAULT_EXCLUDES`] are always left out), except files
//! over [`MAX_FILE_BYTES`].
//!
//! Restoring a point:
//! 1. records a "Before undo" point first, so an undo can itself be undone;
//! 2. writes every file of the point back (folders, executable bits and
//!    symlinks included);
//! 3. removes only files that the point lacks **and** that some point
//!    recorded (so they can always be brought back): a file Continuum never
//!    saw is never deleted.

use std::collections::BTreeSet;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// Left out of every point, whatever the project's `.gitignore` says.
pub const DEFAULT_EXCLUDES: &[&str] = &[
    ".git",
    "node_modules/",
    "target/",
    ".venv/",
    "venv/",
    "dist/",
    "build/",
    ".next/",
    ".nuxt/",
    ".svelte-kit/",
    ".turbo/",
    ".cache/",
    "__pycache__/",
    ".DS_Store",
];
/// Files larger than this aren't kept in points (or touched by restores).
pub const MAX_FILE_BYTES: u64 = 20 * 1024 * 1024;
const POINTS_REF: &str = "refs/heads/points";
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
/// Patches longer than this are cut (with a note).
const MAX_PATCH_BYTES: usize = 200 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum RestoreError {
    #[error("{0}")]
    NoGit(String),
    #[error("git {args} failed: {stderr}")]
    Git { args: String, stderr: String },
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("there's no restore point {0}")]
    UnknownPoint(String),
}

pub type Result<T> = std::result::Result<T, RestoreError>;

/// One restore point.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Point {
    /// The commit id.
    pub id: String,
    pub label: String,
    pub at_ms: i64,
    /// Files that differ from the point before it.
    pub files_changed: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
}

/// One file's change between two points.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct FileChange {
    pub path: String,
    pub kind: ChangeKind,
    /// `None` for binary files.
    pub additions: Option<u32>,
    pub deletions: Option<u32>,
}

/// What restoring a point would do to the project folder.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct RestorePlan {
    /// Files that would be written back (they differ or are missing now).
    pub write: Vec<String>,
    /// Files that would be removed (the point lacks them, and a point
    /// recorded them, so they can be brought back).
    pub remove: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct RestoreOutcome {
    /// The point recorded just before restoring (undo the undo with it).
    pub before: Option<Point>,
    pub written: usize,
    pub removed: usize,
}

/// A project's restore points.
#[derive(Clone, Debug)]
pub struct RestoreRepo {
    git: PathBuf,
    git_dir: PathBuf,
    work_tree: PathBuf,
}

/// The Git to use, or why there's none. On macOS `/usr/bin/git` is a stub
/// that opens an installer when the developer tools are missing, so it's
/// only used when they're installed.
pub fn find_git() -> std::result::Result<PathBuf, String> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
    for dir in dirs {
        let candidate = dir.join("git");
        if !candidate.is_file() {
            continue;
        }
        if cfg!(target_os = "macos") && candidate == Path::new("/usr/bin/git") {
            let tools = [
                "/Library/Developer/CommandLineTools/usr/bin/git",
                "/Applications/Xcode.app/Contents/Developer/usr/bin/git",
            ];
            if !tools.iter().any(|t| Path::new(t).is_file()) {
                continue;
            }
        }
        return Ok(candidate);
    }
    Err("Restore points need Git. Install the Xcode command line tools (`xcode-select --install`) or Git from git-scm.com.".into())
}

/// Git's version, or why it can't be used.
pub fn git_available() -> std::result::Result<String, String> {
    let git = find_git()?;
    let out = Command::new(&git)
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    } else {
        Err("Git didn't run.".into())
    }
}

/// A point id as Git prints it (hex), checked before it reaches a command
/// line, so nothing else can pass as an option.
fn check_id(id: &str) -> Result<()> {
    if (4..=64).contains(&id.len()) && id.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(RestoreError::UnknownPoint(id.to_owned()))
    }
}

impl RestoreRepo {
    /// Opens (creating if needed) the restore repository at `git_dir` for
    /// the project folder `work_tree`.
    pub fn open(git_dir: &Path, work_tree: &Path) -> Result<Self> {
        let git = find_git().map_err(RestoreError::NoGit)?;
        let work_tree = work_tree.canonicalize()?;
        let repo = RestoreRepo {
            git,
            git_dir: git_dir.to_path_buf(),
            work_tree,
        };
        if !git_dir.join("HEAD").is_file() {
            std::fs::create_dir_all(git_dir)?;
            repo.setup(&["init", "-q", "--bare"])?;
            repo.setup(&["config", "core.bare", "false"])?;
            repo.setup(&["config", "gc.auto", "0"])?;
        }
        std::fs::create_dir_all(git_dir.join("info"))?;
        std::fs::create_dir_all(git_dir.join("continuum-no-hooks"))?;
        std::fs::write(
            git_dir.join("info/exclude"),
            format!(
                "# Continuum restore points leave these out.\n{}\n",
                DEFAULT_EXCLUDES.join("\n")
            ),
        )?;
        Ok(repo)
    }

    /// Runs a one-time setup command on the repository alone (Git refuses
    /// `init` with a work tree given).
    fn setup(&self, args: &[&str]) -> Result<()> {
        let out = Command::new(&self.git)
            .arg("--git-dir")
            .arg(&self.git_dir)
            .args(args)
            .current_dir(&self.git_dir)
            .stdin(Stdio::null())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .output()?;
        if !out.status.success() {
            return Err(RestoreError::Git {
                args: args.join(" "),
                stderr: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
            });
        }
        Ok(())
    }

    pub fn work_tree(&self) -> &Path {
        &self.work_tree
    }

    fn command(&self, args: &[&str], index: Option<&Path>) -> Command {
        let mut c = Command::new(&self.git);
        c.arg("--git-dir")
            .arg(&self.git_dir)
            .arg("--work-tree")
            .arg(&self.work_tree)
            .arg("-c")
            .arg(format!(
                "core.hooksPath={}",
                self.git_dir.join("continuum-no-hooks").display()
            ))
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.autocrlf=false",
                "-c",
                "core.quotepath=false",
                "-c",
                "core.symlinks=true",
            ])
            .args(args)
            .current_dir(&self.work_tree)
            .stdin(Stdio::null())
            // Only this repository's own config counts.
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_AUTHOR_NAME", "Continuum")
            .env("GIT_AUTHOR_EMAIL", "continuum@localhost")
            .env("GIT_COMMITTER_NAME", "Continuum")
            .env("GIT_COMMITTER_EMAIL", "continuum@localhost")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE");
        if let Some(i) = index {
            c.env("GIT_INDEX_FILE", i);
        }
        c
    }

    fn run(&self, args: &[&str], index: Option<&Path>, input: Option<&[u8]>) -> Result<Output> {
        let mut c = self.command(args, index);
        c.stdout(Stdio::piped()).stderr(Stdio::piped());
        if input.is_some() {
            c.stdin(Stdio::piped());
        }
        let mut child = c.spawn()?;
        if let (Some(bytes), Some(mut stdin)) = (input, child.stdin.take()) {
            stdin.write_all(bytes)?;
        }
        let out = child.wait_with_output()?;
        if !out.status.success() {
            return Err(RestoreError::Git {
                args: args.join(" "),
                stderr: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
            });
        }
        Ok(out)
    }

    fn text(&self, args: &[&str]) -> Result<String> {
        Ok(String::from_utf8_lossy(&self.run(args, None, None)?.stdout)
            .trim()
            .to_owned())
    }

    /// The newest point's id, if any.
    fn head(&self) -> Result<Option<String>> {
        match self.run(&["rev-parse", "--verify", "-q", POINTS_REF], None, None) {
            Ok(out) => Ok(Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())),
            Err(RestoreError::Git { .. }) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// A temporary index file path inside the restore repository.
    fn temp_index(&self) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        self.git_dir
            .join(format!("continuum-index-{}-{nanos}", std::process::id()))
    }

    /// The files a point would hold right now, relative to the project.
    fn current_files(&self, index: &Path) -> Result<Vec<String>> {
        let out = self.run(
            &[
                "ls-files",
                "-z",
                "--others",
                "--cached",
                "--exclude-standard",
            ],
            Some(index),
            None,
        )?;
        let mut files: Vec<String> = out
            .stdout
            .split(|b| *b == 0)
            .filter(|p| !p.is_empty())
            .map(|p| String::from_utf8_lossy(p).into_owned())
            .filter(|p| {
                let full = self.work_tree.join(p);
                match std::fs::symlink_metadata(&full) {
                    Ok(m) if m.file_type().is_symlink() => true,
                    Ok(m) => m.is_file() && m.len() <= MAX_FILE_BYTES,
                    Err(_) => false,
                }
            })
            .collect();
        files.sort();
        files.dedup();
        Ok(files)
    }

    /// The tree of the project's files as they are now.
    fn current_tree(&self) -> Result<String> {
        let index = self.temp_index();
        let result = (|| {
            let files = self.current_files(&index)?;
            if files.is_empty() {
                return Ok(EMPTY_TREE.to_owned());
            }
            let mut list = Vec::new();
            for f in &files {
                list.extend_from_slice(f.as_bytes());
                list.push(0);
            }
            self.run(
                &[
                    "add",
                    "--force",
                    "--pathspec-from-file=-",
                    "--pathspec-file-nul",
                ],
                Some(&index),
                Some(&list),
            )?;
            Ok(
                String::from_utf8_lossy(&self.run(&["write-tree"], Some(&index), None)?.stdout)
                    .trim()
                    .to_owned(),
            )
        })();
        let _ = std::fs::remove_file(&index);
        result
    }

    fn tree_of(&self, point: &str) -> Result<String> {
        self.text(&["rev-parse", &format!("{point}^{{tree}}")])
            .map_err(|_| RestoreError::UnknownPoint(point.to_owned()))
    }

    /// Records the project's files as a new point. `None` when nothing
    /// changed since the last point.
    pub fn record(&self, label: &str) -> Result<Option<Point>> {
        let tree = self.current_tree()?;
        let parent = self.head()?;
        if let Some(p) = &parent {
            if self.tree_of(p)? == tree {
                return Ok(None);
            }
        }
        let label = label.replace(['\n', '\r'], " ");
        let mut args = vec!["commit-tree", tree.as_str(), "-m", label.as_str()];
        if let Some(p) = &parent {
            args.extend(["-p", p.as_str()]);
        }
        let commit = self.text(&args)?;
        let mut update = vec!["update-ref", POINTS_REF, commit.as_str()];
        if let Some(p) = &parent {
            update.push(p.as_str());
        }
        self.run(&update, None, None)?;
        self.point(&commit).map(Some)
    }

    fn point(&self, id: &str) -> Result<Point> {
        let line = self
            .text(&["log", "-1", "--format=%H%x1f%ct%x1f%s", id])
            .map_err(|_| RestoreError::UnknownPoint(id.to_owned()))?;
        let mut parts = line.split('\u{1f}');
        let id = parts.next().unwrap_or_default().to_owned();
        let at: i64 = parts.next().unwrap_or("0").parse().unwrap_or(0);
        let label = parts.next().unwrap_or_default().to_owned();
        let files_changed = self.changes(None, &id)?.len();
        Ok(Point {
            id,
            label,
            at_ms: at * 1000,
            files_changed,
        })
    }

    /// Every point, newest first.
    pub fn list(&self) -> Result<Vec<Point>> {
        if self.head()?.is_none() {
            return Ok(Vec::new());
        }
        let ids = self.text(&["rev-list", POINTS_REF])?;
        ids.lines().map(|id| self.point(id)).collect()
    }

    /// The point before `point`, or the empty tree for the first one.
    fn parent_or_empty(&self, point: &str) -> Result<String> {
        match self.run(
            &["rev-parse", "--verify", "-q", &format!("{point}^")],
            None,
            None,
        ) {
            Ok(out) => Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned()),
            Err(RestoreError::Git { .. }) => Ok(EMPTY_TREE.to_owned()),
            Err(e) => Err(e),
        }
    }

    /// Files changed from `from` (default: the point before `to`) to `to`.
    pub fn changes(&self, from: Option<&str>, to: &str) -> Result<Vec<FileChange>> {
        check_id(to)?;
        if let Some(f) = from {
            check_id(f)?;
        }
        let from = match from {
            Some(f) => f.to_owned(),
            None => self.parent_or_empty(to)?,
        };
        let status = self.text(&["diff", "--no-renames", "--name-status", &from, to])?;
        let numstat = self.text(&["diff", "--no-renames", "--numstat", &from, to])?;
        let mut counts = std::collections::HashMap::new();
        for line in numstat.lines() {
            let mut p = line.splitn(3, '\t');
            let (a, d, path) = (p.next(), p.next(), p.next());
            if let (Some(a), Some(d), Some(path)) = (a, d, path) {
                counts.insert(path.to_owned(), (a.parse().ok(), d.parse().ok()));
            }
        }
        Ok(status
            .lines()
            .filter_map(|line| {
                let (kind, path) = line.split_once('\t')?;
                let kind = match kind.chars().next()? {
                    'A' => ChangeKind::Added,
                    'D' => ChangeKind::Deleted,
                    _ => ChangeKind::Modified,
                };
                let (additions, deletions) = counts.get(path).copied().unwrap_or((None, None));
                Some(FileChange {
                    path: path.to_owned(),
                    kind,
                    additions,
                    deletions,
                })
            })
            .collect())
    }

    /// The unified diff of one file from `from` (default: the point before
    /// `to`) to `to`.
    pub fn patch(&self, from: Option<&str>, to: &str, path: &str) -> Result<String> {
        check_id(to)?;
        if let Some(f) = from {
            check_id(f)?;
        }
        let from = match from {
            Some(f) => f.to_owned(),
            None => self.parent_or_empty(to)?,
        };
        let out = self.run(&["diff", "--no-renames", &from, to, "--", path], None, None)?;
        let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
        if text.len() > MAX_PATCH_BYTES {
            let mut cut = MAX_PATCH_BYTES;
            while !text.is_char_boundary(cut) {
                cut -= 1;
            }
            text.truncate(cut);
            text.push_str("\n… (diff cut; open the file to see the rest)\n");
        }
        Ok(text)
    }

    fn files_in(&self, point: &str) -> Result<BTreeSet<String>> {
        let out = self.run(&["ls-tree", "-r", "-z", "--name-only", point], None, None)?;
        Ok(out
            .stdout
            .split(|b| *b == 0)
            .filter(|p| !p.is_empty())
            .map(|p| String::from_utf8_lossy(p).into_owned())
            .collect())
    }

    /// Every file any point holds: the files Continuum has seen, and can
    /// therefore always bring back.
    fn seen(&self) -> Result<BTreeSet<String>> {
        let mut seen = BTreeSet::new();
        if self.head()?.is_none() {
            return Ok(seen);
        }
        for id in self.text(&["rev-list", POINTS_REF])?.lines() {
            seen.extend(self.files_in(id)?);
        }
        Ok(seen)
    }

    /// What restoring `point` would change, without changing anything.
    pub fn plan_restore(&self, point: &str) -> Result<RestorePlan> {
        check_id(point)?;
        self.tree_of(point)?;
        let now = self.current_tree()?;
        let diff = self.text(&["diff", "--no-renames", "--name-status", &now, point])?;
        let seen = self.seen()?;
        let mut plan = RestorePlan::default();
        for line in diff.lines() {
            let Some((kind, path)) = line.split_once('\t') else {
                continue;
            };
            if kind.starts_with('D') {
                if seen.contains(path) {
                    plan.remove.push(path.to_owned());
                }
            } else {
                plan.write.push(path.to_owned());
            }
        }
        Ok(plan)
    }

    /// Restores the project's files to `point` (see the module docs).
    pub fn restore(&self, point: &str) -> Result<RestoreOutcome> {
        check_id(point)?;
        let plan = self.plan_restore(point)?;
        let short: String = point.chars().take(8).collect();
        let before = self.record(&format!("Before undo to {short}"))?;
        // Write every file of the point back through a temporary index.
        let index = self.temp_index();
        let written = (|| {
            self.run(&["read-tree", point], Some(&index), None)?;
            if !self.files_in(point)?.is_empty() {
                self.run(&["checkout-index", "-a", "-f"], Some(&index), None)?;
            }
            Ok::<_, RestoreError>(plan.write.len())
        })();
        let _ = std::fs::remove_file(&index);
        let written = written?;
        let mut removed = 0;
        for path in &plan.remove {
            let full = self.work_tree.join(path);
            let is_file = std::fs::symlink_metadata(&full)
                .map(|m| !m.is_dir())
                .unwrap_or(false);
            if is_file && std::fs::remove_file(&full).is_ok() {
                removed += 1;
                remove_empty_parents(&full, &self.work_tree);
            }
        }
        Ok(RestoreOutcome {
            before,
            written,
            removed,
        })
    }
}

/// Removes folders left empty by a restore, up to (not including) `root`.
fn remove_empty_parents(file: &Path, root: &Path) {
    let mut dir = file.parent();
    while let Some(d) = dir {
        if d == root || !d.starts_with(root) || std::fs::remove_dir(d).is_err() {
            break;
        }
        dir = d.parent();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    struct Fixture {
        _dir: tempfile::TempDir,
        project: PathBuf,
        repo: RestoreRepo,
    }

    fn fixture() -> Option<Fixture> {
        if git_available().is_err() {
            eprintln!("git isn't installed; skipping restore point tests");
            return None;
        }
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("project");
        std::fs::create_dir_all(&project).unwrap();
        let repo = RestoreRepo::open(&dir.path().join("restore/p1.git"), &project).unwrap();
        let project = project.canonicalize().unwrap();
        Some(Fixture {
            _dir: dir,
            project,
            repo,
        })
    }

    fn write(root: &Path, path: &str, text: &str) {
        let p = root.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn read(root: &Path, path: &str) -> Option<String> {
        std::fs::read_to_string(root.join(path)).ok()
    }

    #[test]
    fn points_record_list_and_describe_changes() {
        let Some(f) = fixture() else { return };
        write(&f.project, "index.html", "<h1>One</h1>\n");
        write(&f.project, "src/app.js", "let a = 1;\n");
        let first = f.repo.record("Codex: first page").unwrap().unwrap();
        assert_eq!(first.files_changed, 2);
        assert!(
            f.repo.record("nothing new").unwrap().is_none(),
            "no change, no point"
        );

        write(&f.project, "index.html", "<h1>Two</h1>\n");
        std::fs::remove_file(f.project.join("src/app.js")).unwrap();
        write(&f.project, "about.html", "<p>About</p>\n");
        let second = f.repo.record("Claude: about page").unwrap().unwrap();
        let list = f.repo.list().unwrap();
        assert_eq!(
            list.iter().map(|p| p.label.as_str()).collect::<Vec<_>>(),
            ["Claude: about page", "Codex: first page"]
        );
        let changes = f.repo.changes(None, &second.id).unwrap();
        let kinds: Vec<_> = changes.iter().map(|c| (c.path.as_str(), c.kind)).collect();
        assert!(kinds.contains(&("about.html", ChangeKind::Added)));
        assert!(kinds.contains(&("index.html", ChangeKind::Modified)));
        assert!(kinds.contains(&("src/app.js", ChangeKind::Deleted)));
        let patch = f.repo.patch(None, &second.id, "index.html").unwrap();
        assert!(patch.contains("-<h1>One</h1>") && patch.contains("+<h1>Two</h1>"));
    }

    #[test]
    fn point_ids_that_look_like_options_are_refused() {
        let Some(f) = fixture() else { return };
        assert!(matches!(
            f.repo.plan_restore("--output=/tmp/x"),
            Err(RestoreError::UnknownPoint(_))
        ));
        assert!(matches!(
            f.repo.changes(Some("-p"), "abcd"),
            Err(RestoreError::UnknownPoint(_))
        ));
    }

    #[test]
    fn ignored_and_huge_files_are_left_out() {
        let Some(f) = fixture() else { return };
        write(&f.project, ".gitignore", "secret.env\n");
        write(&f.project, "secret.env", "TOKEN=x\n");
        write(&f.project, "node_modules/pkg/index.js", "x\n");
        write(&f.project, "app.js", "x\n");
        let big = f.project.join("video.bin");
        let file = std::fs::File::create(&big).unwrap();
        file.set_len(MAX_FILE_BYTES + 1024 * 1024).unwrap();
        let p = f.repo.record("first").unwrap().unwrap();
        let files = f.repo.files_in(&p.id).unwrap();
        assert!(files.contains("app.js") && files.contains(".gitignore"));
        assert!(
            !files.contains("secret.env"),
            "the project's .gitignore is honored"
        );
        assert!(
            !files.iter().any(|f| f.starts_with("node_modules")),
            "default excludes apply"
        );
        assert!(
            !files.contains("video.bin"),
            "files over the size cap are skipped"
        );
    }

    #[test]
    fn restore_brings_files_back_and_can_itself_be_undone() {
        let Some(f) = fixture() else { return };
        write(&f.project, "index.html", "v1\n");
        write(&f.project, "css/site.css", "body{}\n");
        let first = f.repo.record("v1").unwrap().unwrap();
        write(&f.project, "index.html", "v2\n");
        std::fs::remove_file(f.project.join("css/site.css")).unwrap();
        write(&f.project, "js/added.js", "new\n");
        f.repo.record("v2").unwrap().unwrap();
        // A file the user made after the last point: Continuum never saw it.
        write(&f.project, "notes-by-me.txt", "mine\n");

        let plan = f.repo.plan_restore(&first.id).unwrap();
        assert!(plan.write.contains(&"index.html".to_owned()));
        assert!(plan.write.contains(&"css/site.css".to_owned()));
        assert_eq!(plan.remove, vec!["js/added.js".to_owned()]);

        let outcome = f.repo.restore(&first.id).unwrap();
        assert_eq!(read(&f.project, "index.html").as_deref(), Some("v1\n"));
        assert_eq!(
            read(&f.project, "css/site.css").as_deref(),
            Some("body{}\n")
        );
        assert!(!f.project.join("js/added.js").exists());
        assert!(!f.project.join("js").exists(), "the emptied folder is gone");
        assert_eq!(
            read(&f.project, "notes-by-me.txt").as_deref(),
            Some("mine\n"),
            "never seen, never deleted"
        );
        assert_eq!(outcome.removed, 1);

        // Undo the undo.
        let before = outcome.before.unwrap();
        f.repo.restore(&before.id).unwrap();
        assert_eq!(read(&f.project, "index.html").as_deref(), Some("v2\n"));
        assert_eq!(read(&f.project, "js/added.js").as_deref(), Some("new\n"));
        assert!(!f.project.join("css/site.css").exists());
    }

    #[test]
    fn the_projects_own_git_repository_is_never_touched() {
        let Some(f) = fixture() else { return };
        let git = find_git().unwrap();
        let ok = Command::new(&git)
            .args(["init", "-q"])
            .current_dir(&f.project)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let head_before = std::fs::read(f.project.join(".git/HEAD")).unwrap();
        let config_before = std::fs::read(f.project.join(".git/config")).unwrap();
        write(&f.project, "a.txt", "1\n");
        let p = f.repo.record("one").unwrap().unwrap();
        assert!(!f
            .repo
            .files_in(&p.id)
            .unwrap()
            .iter()
            .any(|f| f.starts_with(".git")));
        write(&f.project, "a.txt", "2\n");
        f.repo.record("two").unwrap();
        f.repo.restore(&p.id).unwrap();
        assert_eq!(
            std::fs::read(f.project.join(".git/HEAD")).unwrap(),
            head_before
        );
        assert_eq!(
            std::fs::read(f.project.join(".git/config")).unwrap(),
            config_before
        );
        assert!(
            !f.project.join(".git/index").exists(),
            "nothing was staged in the user's repository"
        );
    }

    #[cfg(unix)]
    #[test]
    fn executable_bits_and_symlinks_survive_a_restore() {
        use std::os::unix::fs::PermissionsExt;
        let Some(f) = fixture() else { return };
        write(&f.project, "bin/run.sh", "#!/bin/sh\necho hi\n");
        std::fs::set_permissions(
            f.project.join("bin/run.sh"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        std::os::unix::fs::symlink("bin/run.sh", f.project.join("run")).unwrap();
        let p = f.repo.record("one").unwrap().unwrap();
        std::fs::remove_file(f.project.join("bin/run.sh")).unwrap();
        std::fs::remove_file(f.project.join("run")).unwrap();
        f.repo.record("two").unwrap();
        f.repo.restore(&p.id).unwrap();
        let mode = std::fs::metadata(f.project.join("bin/run.sh"))
            .unwrap()
            .permissions()
            .mode();
        assert!(mode & 0o111 != 0, "still executable");
        let link = std::fs::read_link(f.project.join("run")).unwrap();
        assert_eq!(link, PathBuf::from("bin/run.sh"));
    }
}
