//! Live preview (ADR 0010): runs a project's dev server, or serves a plain
//! website with a tiny built-in server, and shows it in a separate
//! "Preview" window.
//!
//! The Preview window has no capabilities (`capabilities/default.json`
//! covers only `main`), so the previewed app can't call Continuum. The
//! built-in server listens on 127.0.0.1 only and serves files inside the
//! project folder only. Dev commands come from the stack catalog, or from
//! the project's own `package.json` scripts, which are the project's code
//! that the user asked to run.

use crate::state::AppState;
use continuum_core::ProjectId;
use serde::Serialize;
use serde_json::json;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

type CmdResult<T> = Result<T, String>;

pub const PREVIEW_EVENT: &str = "continuum-preview";
const WINDOW: &str = "preview";
const START_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_SERVED_BYTES: u64 = 50 * 1024 * 1024;

/// How a project is previewed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    /// Serve the folder (it has an `index.html` and no dev command).
    Static,
    /// Run `install` (when dependencies are missing), then `dev`, through
    /// `/bin/sh -c`, and wait for a local URL.
    Command {
        install: Option<String>,
        dev: String,
        port: Option<u16>,
    },
}

/// Decides how to preview a project from its stack and its files.
pub fn plan_for(root: &Path, stack: Option<&continuum_core::stack::Stack>) -> Result<Plan, String> {
    if let Some(s) = stack {
        if let Some(dev) = s.conventions.dev {
            if s.conventions.port.is_some() {
                let install = s.conventions.install.filter(|_| needs_install(root));
                return Ok(Plan::Command {
                    install: install.map(str::to_owned),
                    dev: dev.to_owned(),
                    port: s.conventions.port,
                });
            }
        }
    }
    let package = root.join("package.json");
    if let Ok(text) = std::fs::read_to_string(&package) {
        let json: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        let scripts = &json["scripts"];
        let dev = ["dev", "start", "serve"]
            .iter()
            .find(|k| scripts[**k].is_string())
            .map(|k| format!("npm run {k}"));
        if let Some(dev) = dev {
            return Ok(Plan::Command {
                install: needs_install(root).then(|| "npm install".to_owned()),
                dev,
                port: None,
            });
        }
    }
    if root.join("manage.py").is_file() {
        return Ok(Plan::Command {
            install: None,
            dev: "python3 manage.py runserver".into(),
            port: Some(8000),
        });
    }
    if root.join("index.html").is_file() || root.join("public/index.html").is_file() {
        return Ok(Plan::Static);
    }
    Err("This project has no web page to preview yet (no dev command and no index.html).".into())
}

/// Node projects whose dependencies aren't installed yet.
fn needs_install(root: &Path) -> bool {
    root.join("package.json").is_file() && !root.join("node_modules").is_dir()
}

/// The first local URL a dev server prints.
pub fn find_url(line: &str) -> Option<String> {
    let clean = strip_ansi(line);
    for prefix in [
        "http://localhost:",
        "http://127.0.0.1:",
        "http://0.0.0.0:",
        "http://[::1]:",
    ] {
        if let Some(i) = clean.find(prefix) {
            let rest = &clean[i + prefix.len()..];
            let port: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(p) = port.parse::<u16>() {
                let tail: String = rest[port.len()..]
                    .chars()
                    .take_while(|c| !c.is_whitespace() && *c != ')' && *c != ',')
                    .collect();
                let path = if tail.starts_with('/') {
                    tail
                } else {
                    "/".into()
                };
                return Some(format!("http://localhost:{p}{path}"));
            }
        }
    }
    None
}

fn strip_ansi(line: &str) -> String {
    let mut out = String::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for n in chars.by_ref() {
                if n.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

// ------------------------------------------------------------- running

enum Running {
    Process(Box<continuum_supervisor::SupervisedProcess>),
    Server(tokio::task::JoinHandle<()>),
}

struct Preview {
    url: String,
    running: Running,
}

fn previews() -> &'static Mutex<HashMap<String, Preview>> {
    static PREVIEWS: OnceLock<Mutex<HashMap<String, Preview>>> = OnceLock::new();
    PREVIEWS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The URL a project's preview runs at, if it's running (agents are told).
pub fn current_url(project_id: &str) -> Option<String> {
    previews()
        .lock()
        .ok()?
        .get(project_id)
        .map(|p| p.url.clone())
}

#[derive(Serialize)]
pub struct PreviewView {
    url: Option<String>,
}

fn emit(app: &AppHandle, project: &str, kind: &str, text: &str) {
    let _ = app.emit(
        PREVIEW_EVENT,
        json!({ "project_id": project, "kind": kind, "text": text }),
    );
}

#[tauri::command]
pub fn preview_status(project_id: String) -> CmdResult<PreviewView> {
    Ok(PreviewView {
        url: current_url(&project_id),
    })
}

/// Starts (or reopens) a project's preview and opens the Preview window.
#[tauri::command]
pub async fn preview_start(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: String,
) -> CmdResult<PreviewView> {
    let project = state
        .store
        .project(&ProjectId::new(&project_id))
        .map_err(|_| "That project no longer exists.".to_owned())?;
    if let Some(url) = current_url(&project_id) {
        open_window(&app, &url, &project.name)?;
        return Ok(PreviewView { url: Some(url) });
    }
    let stack = project
        .settings
        .get("stack")
        .and_then(|s| s.as_str())
        .and_then(continuum_core::stack::find);
    let root = project.root.clone();
    let plan = plan_for(&root, stack)?;
    let (url, running) = match plan {
        Plan::Static => {
            let (url, handle) = serve_static(root).await?;
            emit(
                &app,
                &project_id,
                "line",
                &format!("Serving the project folder at {url}"),
            );
            (url, Running::Server(handle))
        }
        Plan::Command { install, dev, port } => {
            if let Some(cmd) = install {
                emit(&app, &project_id, "line", &format!("$ {cmd}"));
                run_to_end(&app, &project_id, &root, &cmd).await?;
            }
            emit(&app, &project_id, "line", &format!("$ {dev}"));
            start_dev(&app, &project_id, &root, &dev, port).await?
        }
    };
    if let Ok(mut map) = previews().lock() {
        map.insert(
            project_id.clone(),
            Preview {
                url: url.clone(),
                running,
            },
        );
    }
    emit(&app, &project_id, "ready", &url);
    open_window(&app, &url, &project.name)?;
    Ok(PreviewView { url: Some(url) })
}

/// Stops a project's preview and closes the Preview window.
#[tauri::command]
pub async fn preview_stop(app: AppHandle, project_id: String) -> CmdResult<()> {
    let preview = previews()
        .lock()
        .ok()
        .and_then(|mut m| m.remove(&project_id));
    if let Some(p) = preview {
        stop(p).await;
    }
    if let Some(w) = app.get_webview_window(WINDOW) {
        let _ = w.close();
    }
    emit(&app, &project_id, "stopped", "");
    Ok(())
}

/// Opens the preview URL in the user's default browser.
#[tauri::command]
pub fn preview_open_in_browser(project_id: String) -> CmdResult<()> {
    let url = current_url(&project_id).ok_or("The preview isn't running.")?;
    if !url.starts_with("http://localhost:") {
        return Err("Only local previews open from here.".into());
    }
    std::process::Command::new("/usr/bin/open")
        .arg(&url)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

async fn stop(p: Preview) {
    match p.running {
        Running::Process(mut proc) => {
            let _ = proc
                .terminate(continuum_supervisor::TerminationPolicy::quick())
                .await;
        }
        Running::Server(handle) => handle.abort(),
    }
}

/// Longest the app waits, while quitting, for preview servers to stop.
const EXIT_STOP_LIMIT: Duration = Duration::from_secs(3);

/// Stops every preview (when the app quits).
///
/// Each dev server gets the same verified ladder as the Stop button
/// (SIGINT, SIGTERM, then SIGKILL to its group and the descendants found),
/// all in parallel. The quick ladder ends within about a second; the outer
/// limit keeps quitting bounded. Anything still alive after that is killed
/// when its supervisor is dropped.
pub fn stop_all() {
    let all: Vec<Preview> = previews()
        .lock()
        .map(|mut m| m.drain().map(|(_, p)| p).collect())
        .unwrap_or_default();
    let mut procs = Vec::new();
    for p in all {
        match p.running {
            Running::Process(proc) => procs.push(proc),
            Running::Server(handle) => handle.abort(),
        }
    }
    if procs.is_empty() {
        return;
    }
    tauri::async_runtime::block_on(async move {
        // Dropping a JoinSet aborts unfinished tasks instead of detaching them.
        let mut stops = tokio::task::JoinSet::new();
        for mut proc in procs {
            stops.spawn(async move {
                let _ = proc
                    .terminate(continuum_supervisor::TerminationPolicy::quick())
                    .await;
            });
        }
        let _ = tokio::time::timeout(EXIT_STOP_LIMIT, async {
            while stops.join_next().await.is_some() {}
        })
        .await;
    });
}

fn open_window(app: &AppHandle, url: &str, name: &str) -> CmdResult<()> {
    let parsed: tauri::Url = url
        .parse()
        .map_err(|_| "That isn't a valid preview address.".to_owned())?;
    if parsed.host_str() != Some("localhost") {
        return Err("Only local previews are opened.".into());
    }
    if let Some(w) = app.get_webview_window(WINDOW) {
        w.navigate(parsed).map_err(|e| e.to_string())?;
        let _ = w.set_title(&format!("Preview · {name}"));
        let _ = w.show();
        let _ = w.set_focus();
        return Ok(());
    }
    tauri::WebviewWindowBuilder::new(app, WINDOW, tauri::WebviewUrl::External(parsed))
        .title(format!("Preview · {name}"))
        .inner_size(1200.0, 800.0)
        .build()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn shell(root: &Path, cmd: &str) -> tokio::process::Command {
    let mut c = tokio::process::Command::new("/bin/sh");
    c.args(["-c", cmd])
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("NO_COLOR", "1")
        .env("FORCE_COLOR", "0")
        .env("BROWSER", "none");
    // Same PATH as agents get (Node, Python, Cargo…).
    if let Some(node) = continuum_agents::discovery::find_on_path("node") {
        c.env("PATH", continuum_agents::process::child_path(&node));
    }
    c
}

/// Runs a setup command (an install) to the end, streaming its output.
async fn run_to_end(app: &AppHandle, project: &str, root: &Path, cmd: &str) -> CmdResult<()> {
    let mut command = shell(root, cmd);
    let mut proc =
        continuum_supervisor::SupervisedProcess::spawn(&mut command).map_err(|e| e.to_string())?;
    let readers = stream_output(app, project, &mut proc, None);
    let status = tokio::time::timeout(Duration::from_secs(900), proc.child_mut().wait()).await;
    let _ = proc
        .terminate(continuum_supervisor::TerminationPolicy::quick())
        .await;
    for r in readers {
        let _ = r.await;
    }
    match status {
        Ok(Ok(s)) if s.success() => Ok(()),
        Ok(Ok(s)) => Err(format!("`{cmd}` failed ({s}).")),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err(format!("`{cmd}` took longer than 15 minutes.")),
    }
}

/// Streams a process's output as preview log lines; the first local URL it
/// prints goes to `url_tx`.
fn stream_output(
    app: &AppHandle,
    project: &str,
    proc: &mut continuum_supervisor::SupervisedProcess,
    url_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
) -> Vec<tokio::task::JoinHandle<()>> {
    let child = proc.child_mut();
    let outs: Vec<Box<dyn tokio::io::AsyncRead + Unpin + Send>> = [
        child
            .stdout
            .take()
            .map(|o| Box::new(o) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
        child
            .stderr
            .take()
            .map(|e| Box::new(e) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
    ]
    .into_iter()
    .flatten()
    .collect();
    outs.into_iter()
        .map(|out| {
            let app = app.clone();
            let project = project.to_owned();
            let tx = url_tx.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(out).lines();
                let mut shown = 0usize;
                while let Ok(Some(line)) = lines.next_line().await {
                    if let (Some(tx), Some(url)) = (&tx, find_url(&line)) {
                        let _ = tx.send(url);
                    }
                    if shown < 500 && !line.trim().is_empty() {
                        shown += 1;
                        emit(
                            &app,
                            &project,
                            "line",
                            &continuum_agents::process::excerpt(&strip_ansi(&line), 300),
                        );
                    }
                }
            })
        })
        .collect()
}

/// Starts a dev server and waits until it prints its URL (or, with a known
/// port, until something answers there).
async fn start_dev(
    app: &AppHandle,
    project: &str,
    root: &Path,
    cmd: &str,
    port: Option<u16>,
) -> CmdResult<(String, Running)> {
    let mut command = shell(root, cmd);
    let mut proc =
        continuum_supervisor::SupervisedProcess::spawn(&mut command).map_err(|e| e.to_string())?;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let _readers = stream_output(app, project, &mut proc, Some(tx));
    let deadline = tokio::time::Instant::now() + START_TIMEOUT;
    loop {
        if let Ok(Some(status)) = proc.child_mut().try_wait() {
            return Err(format!(
                "`{cmd}` stopped ({status}) before the app was ready. See the preview log."
            ));
        }
        if let Ok(url) = rx.try_recv() {
            return Ok((url, Running::Process(Box::new(proc))));
        }
        if let Some(p) = port {
            if tokio::net::TcpStream::connect(("127.0.0.1", p))
                .await
                .is_ok()
            {
                return Ok((
                    format!("http://localhost:{p}/"),
                    Running::Process(Box::new(proc)),
                ));
            }
        }
        if tokio::time::Instant::now() > deadline {
            let _ = proc
                .terminate(continuum_supervisor::TerminationPolicy::quick())
                .await;
            return Err(
                "The dev server didn't start within two minutes. See the preview log.".into(),
            );
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}

// ------------------------------------------------------- static server

/// Serves `root` on 127.0.0.1 at a free port; returns the URL and the
/// server task.
pub async fn serve_static(root: PathBuf) -> CmdResult<(String, tokio::task::JoinHandle<()>)> {
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let base = if root.join("index.html").is_file() || !root.join("public/index.html").is_file() {
        root
    } else {
        root.join("public")
    };
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let base = Arc::new(base);
    let handle = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let base = base.clone();
            tokio::spawn(async move {
                let _ = serve_one(stream, &base).await;
            });
        }
    });
    Ok((format!("http://localhost:{port}/"), handle))
}

async fn serve_one(mut stream: tokio::net::TcpStream, base: &Path) -> std::io::Result<()> {
    let mut buf = vec![0u8; 8192];
    let n = tokio::time::timeout(Duration::from_secs(10), stream.read(&mut buf))
        .await
        .unwrap_or(Ok(0))?;
    let request = String::from_utf8_lossy(&buf[..n]);
    let mut parts = request.split_whitespace();
    let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or("/"));
    let response = match (method, resolve(base, target)) {
        ("GET" | "HEAD", Some(file)) => match tokio::fs::read(&file).await {
            Ok(body) => {
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
                    content_type(&file),
                    body.len()
                );
                let mut out = head.into_bytes();
                if method == "GET" {
                    out.extend_from_slice(&body);
                }
                out
            }
            Err(_) => not_found(),
        },
        ("GET" | "HEAD", None) => not_found(),
        _ => b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .to_vec(),
    };
    stream.write_all(&response).await?;
    stream.shutdown().await
}

fn not_found() -> Vec<u8> {
    let body = "<h1>Not found</h1>";
    format!(
        "HTTP/1.1 404 Not Found\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

/// Maps a request path to a file inside `base`, or `None`. Refuses `..`,
/// hidden files, and anything (including through links) outside `base`.
pub fn resolve(base: &Path, target: &str) -> Option<PathBuf> {
    let path = target.split(['?', '#']).next().unwrap_or("/");
    let decoded = percent_decode(path)?;
    let mut rel = PathBuf::new();
    for part in decoded.split('/').filter(|p| !p.is_empty()) {
        if part == ".." || part == "." || part.starts_with('.') || part.contains('\\') {
            return None;
        }
        rel.push(part);
    }
    if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return None;
    }
    let mut file = base.join(&rel);
    if file.is_dir() {
        file = file.join("index.html");
    }
    let real = file.canonicalize().ok()?;
    let meta = std::fs::metadata(&real).ok()?;
    (real.starts_with(base) && meta.is_file() && meta.len() <= MAX_SERVED_BYTES).then_some(real)
}

fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn content_type(file: &Path) -> &'static str {
    match file
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .as_deref()
    {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("json" | "map") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("avif") => "image/avif",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("ttf") => "font/ttf",
        Some("glb") => "model/gltf-binary",
        Some("gltf") => "model/gltf+json",
        Some("wasm") => "application/wasm",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        Some("mp3") => "audio/mpeg",
        Some("txt" | "md") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dev_servers_urls_are_found_in_their_output() {
        assert_eq!(
            find_url("  ➜  Local:   http://localhost:5173/"),
            Some("http://localhost:5173/".into())
        );
        assert_eq!(
            find_url("ready - started server on 0.0.0.0:3000, url: http://localhost:3000"),
            Some("http://localhost:3000/".into())
        );
        assert_eq!(
            find_url("Uvicorn running on http://127.0.0.1:8000 (Press CTRL+C to quit)"),
            Some("http://localhost:8000/".into())
        );
        assert_eq!(
            find_url("\u{1b}[32mhttp://localhost:4321/docs\u{1b}[0m"),
            Some("http://localhost:4321/docs".into())
        );
        assert_eq!(find_url("compiling…"), None);
    }

    #[test]
    fn the_preview_plan_follows_the_stack_then_the_files() {
        let dir = tempfile::tempdir().unwrap();
        assert!(plan_for(dir.path(), None).is_err());
        std::fs::write(dir.path().join("index.html"), "<h1>x</h1>").unwrap();
        assert_eq!(plan_for(dir.path(), None).unwrap(), Plan::Static);
        std::fs::write(
            dir.path().join("package.json"),
            r#"{"scripts":{"dev":"vite"}}"#,
        )
        .unwrap();
        assert_eq!(
            plan_for(dir.path(), None).unwrap(),
            Plan::Command {
                install: Some("npm install".into()),
                dev: "npm run dev".into(),
                port: None
            }
        );
        std::fs::create_dir(dir.path().join("node_modules")).unwrap();
        let next = continuum_core::stack::find("nextjs");
        assert_eq!(
            plan_for(dir.path(), next).unwrap(),
            Plan::Command {
                install: None,
                dev: "npm run dev".into(),
                port: Some(3000)
            }
        );
    }

    #[test]
    fn the_static_server_serves_only_the_project() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("site");
        std::fs::create_dir_all(root.join("css")).unwrap();
        std::fs::write(root.join("index.html"), "<h1>Home</h1>").unwrap();
        std::fs::write(root.join("css/a b.css"), "body{}").unwrap();
        std::fs::write(root.join(".env"), "SECRET=1").unwrap();
        std::fs::write(dir.path().join("outside.txt"), "nope").unwrap();
        std::os::unix::fs::symlink(dir.path().join("outside.txt"), root.join("link.txt")).unwrap();
        let base = root.canonicalize().unwrap();
        assert_eq!(resolve(&base, "/"), Some(base.join("index.html")));
        assert_eq!(
            resolve(&base, "/css/a%20b.css?v=1"),
            Some(base.join("css/a b.css"))
        );
        assert_eq!(resolve(&base, "/../outside.txt"), None);
        assert_eq!(resolve(&base, "/%2e%2e/outside.txt"), None);
        assert_eq!(resolve(&base, "/.env"), None, "hidden files aren't served");
        assert_eq!(
            resolve(&base, "/link.txt"),
            None,
            "links out of the project aren't followed"
        );
        assert_eq!(resolve(&base, "/missing.html"), None);
    }

    #[tokio::test]
    async fn the_static_server_answers_over_http_on_localhost_only() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("index.html"), "<h1>Home</h1>").unwrap();
        let (url, handle) = serve_static(dir.path().to_path_buf()).await.unwrap();
        assert!(url.starts_with("http://localhost:"));
        let port: u16 = url
            .trim_start_matches("http://localhost:")
            .trim_end_matches('/')
            .parse()
            .unwrap();
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        s.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .await
            .unwrap();
        let mut body = String::new();
        s.read_to_string(&mut body).await.unwrap();
        assert!(body.starts_with("HTTP/1.1 200 OK") && body.contains("<h1>Home</h1>"));
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        s.write_all(b"GET /../../etc/passwd HTTP/1.1\r\n\r\n")
            .await
            .unwrap();
        let mut body = String::new();
        s.read_to_string(&mut body).await.unwrap();
        assert!(body.starts_with("HTTP/1.1 404"));
        handle.abort();
    }
}
