//! Telegram remote control: the user's own bot lets them check on Continuum
//! and its agents from their phone, start work, stop tasks and (if they
//! allow it) answer approvals.
//!
//! Setup happens in the app (REMOTE): the user makes a bot with @BotFather
//! and pastes its token; Continuum checks it, keeps it in the macOS
//! Keychain, and shows a one-time pairing code. Sending `/pair CODE` from
//! their Telegram account (or opening the bot's link) pairs that one
//! account. From then on only that account, in a private chat, is obeyed;
//! everything else is ignored.
//!
//! Calls go to `api.telegram.org` with the system `curl`, the request given
//! on stdin so the token never appears in a process list. Updates come by
//! long polling (no server or open port needed). Messages pass through
//! Telegram's servers, as the panel says.

use crate::state::AppState;
use continuum_storage::{MemoryQuery, Store};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::AsyncWriteExt;
use tokio::sync::watch;

type CmdResult<T> = Result<T, String>;

pub const REMOTE_EVENT: &str = "continuum-remote";
const KEYCHAIN_SERVICE: &str = "Continuum Telegram bot";
const KEYCHAIN_ACCOUNT: &str = "continuum";
const K_BOT: &str = "remote.telegram.bot";
const K_PAIRED: &str = "remote.telegram.paired";
const K_OFFSET: &str = "remote.telegram.offset";
const K_NOTIFY: &str = "remote.telegram.notify";
const K_APPROVALS: &str = "remote.telegram.approvals";
const K_PROJECT: &str = "remote.telegram.project";
const K_SEAT: &str = "remote.telegram.seat";
/// Pairing codes last ten minutes and allow five tries.
const CODE_MINUTES: i64 = 10;
const CODE_TRIES: u32 = 5;
/// Telegram's limit is 4096 characters a message.
const MAX_MESSAGE: usize = 3_900;

// ------------------------------------------------------------ pure parts

/// A bot token as @BotFather gives it: digits, a colon, a secret.
pub fn valid_token(token: &str) -> bool {
    let Some((id, secret)) = token.split_once(':') else {
        return false;
    };
    (5..=15).contains(&id.len())
        && id.chars().all(|c| c.is_ascii_digit())
        && (30..=80).contains(&secret.len())
        && secret
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// What a message asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Help,
    Status,
    Projects,
    Use(usize),
    Screens,
    Screen(usize),
    New(String),
    Stop,
    Approvals,
    Remember(String),
    Recall(String),
    Usage,
    Unpair,
    Pair(String),
    /// Plain text: a message for the current project.
    Text(String),
    Unknown(String),
}

/// Reads a message: `/command@bot args` or plain text.
pub fn parse(text: &str) -> Command {
    let text = text.trim();
    if !text.starts_with('/') {
        return Command::Text(text.to_owned());
    }
    let (head, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    let name = head[1..].split('@').next().unwrap_or("").to_lowercase();
    let rest = rest.trim().to_owned();
    let number = || rest.parse::<usize>().ok().filter(|n| *n >= 1);
    match name.as_str() {
        "help" => Command::Help,
        "status" => Command::Status,
        "projects" => Command::Projects,
        "use" => number().map_or(Command::Unknown(text.into()), Command::Use),
        "screens" => Command::Screens,
        "screen" => number().map_or(Command::Unknown(text.into()), Command::Screen),
        "new" if !rest.is_empty() => Command::New(rest),
        "stop" => Command::Stop,
        "approvals" => Command::Approvals,
        "remember" if !rest.is_empty() => Command::Remember(rest),
        "recall" if !rest.is_empty() => Command::Recall(rest),
        "usage" => Command::Usage,
        "unpair" => Command::Unpair,
        // `/start CODE` is what the bot's pairing link sends.
        "pair" | "start" => Command::Pair(rest),
        _ => Command::Unknown(text.into()),
    }
}

/// A pairing code waiting to be sent from the user's Telegram account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pairing {
    pub code: String,
    pub expires_at: i64,
    pub tries: u32,
}

/// Who a message came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sender {
    pub chat_id: i64,
    pub user_id: i64,
    pub private: bool,
    pub name: String,
}

/// The paired account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct Paired {
    pub chat_id: i64,
    pub user_id: i64,
    pub name: String,
}

/// What to do with a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gate {
    /// Not from the paired account, or not a private chat: no reply.
    Ignore,
    /// The code matched: pair this account.
    Pair(Paired),
    /// Reply with this and do nothing else.
    Reply(String),
    /// From the paired account: run it.
    Run(Command),
}

/// The security gate every message passes: only private chats; before
/// pairing only a correct, unexpired code (five tries) is accepted; after
/// pairing only the paired account in its own chat.
pub fn gate(
    sender: &Sender,
    text: &str,
    paired: Option<&Paired>,
    pairing: &mut Option<Pairing>,
    now_ms: i64,
) -> Gate {
    if !sender.private {
        return Gate::Ignore;
    }
    let command = parse(text);
    if let Some(p) = paired {
        if sender.user_id != p.user_id || sender.chat_id != p.chat_id {
            return Gate::Ignore;
        }
        return match command {
            Command::Pair(_) => Gate::Reply("You're already paired.".into()),
            c => Gate::Run(c),
        };
    }
    let Command::Pair(given) = command else {
        return Gate::Ignore;
    };
    let Some(code) = pairing.as_mut() else {
        return Gate::Reply("Open Continuum → REMOTE to get a pairing code first.".into());
    };
    if now_ms > code.expires_at {
        *pairing = None;
        return Gate::Reply("That code expired. Make a new one in Continuum → REMOTE.".into());
    }
    if given.trim() == code.code {
        *pairing = None;
        return Gate::Pair(Paired {
            chat_id: sender.chat_id,
            user_id: sender.user_id,
            name: sender.name.clone(),
        });
    }
    code.tries += 1;
    if code.tries >= CODE_TRIES {
        *pairing = None;
        return Gate::Reply("Too many wrong codes. Make a new one in Continuum → REMOTE.".into());
    }
    Gate::Reply(format!(
        "That code doesn't match ({} tries left).",
        CODE_TRIES - code.tries
    ))
}

/// Splits long text into messages Telegram accepts, at line breaks where
/// possible.
pub fn chunks(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for line in text.lines() {
        let line: String = line.chars().take(MAX_MESSAGE).collect();
        if current.chars().count() + line.chars().count() + 1 > MAX_MESSAGE {
            out.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push('\n');
        }
        current.push_str(&line);
    }
    if !current.trim().is_empty() || out.is_empty() {
        out.push(current);
    }
    out
}

/// A curl config (read from stdin) for one Bot API call: values quoted and
/// escaped as curl's config format requires.
pub fn curl_config(token: &str, method: &str, body: &Value) -> String {
    let quote = |s: &str| {
        let mut out = String::with_capacity(s.len() + 2);
        out.push('"');
        for c in s.chars() {
            match c {
                '\\' => out.push_str("\\\\"),
                '"' => out.push_str("\\\""),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c => out.push(c),
            }
        }
        out.push('"');
        out
    };
    format!(
        "url = {}\nheader = \"Content-Type: application/json\"\ndata-binary = {}\n",
        quote(&format!("https://api.telegram.org/bot{token}/{method}")),
        quote(&body.to_string())
    )
}

fn short(text: &str, n: usize) -> String {
    let t: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > n {
        format!("{}…", t.chars().take(n).collect::<String>())
    } else {
        t
    }
}

/// States of work Continuum watches, to tell the user what changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// Task id → (state, a label, the request, the result or detail).
    pub tasks: HashMap<String, (String, String, String, String)>,
    pub approvals: HashSet<String>,
}

/// What finished, failed or needs the user since the last snapshot.
pub fn changes(before: &Snapshot, after: &Snapshot) -> Vec<String> {
    let mut out = Vec::new();
    for (id, (state, label, request, result)) in &after.tasks {
        let was = before.tasks.get(id).map(|t| t.0.as_str());
        // Unchanged, or already finished last time: not news.
        if was == Some(state.as_str()) || matches!(was, Some("completed" | "failed" | "cancelled"))
        {
            continue;
        }
        let line = match state.as_str() {
            "completed" => format!(
                "✅ {label} finished: {}\n\n{}",
                short(request, 80),
                short(result, 700)
            ),
            "failed" => format!(
                "❌ {label} failed: {}\n{}",
                short(request, 80),
                short(result, 300)
            ),
            "handoff" | "awaiting_approval" => {
                format!("⏸ {label} needs you in Continuum: {}", short(request, 80))
            }
            _ => continue,
        };
        out.push(line);
    }
    let new_approvals = after.approvals.difference(&before.approvals).count();
    if new_approvals > 0 {
        out.push(format!(
            "⏸ {new_approvals} approval request(s) waiting. Send /approvals."
        ));
    }
    out.sort();
    out
}

const HELP: &str = "Continuum remote\n\n\
/status — screens, running work and usage\n\
/new <request> — start a new project\n\
<any text> — send it to the current project\n\
/projects — recent projects; /use N picks one\n\
/screens — agent screens; /screen N picks one\n\
/stop — stop running work\n\
/approvals — answer agents' requests (if allowed in the app)\n\
/remember <note> — add to the shared memory\n\
/recall <words> — search the memory\n\
/usage — plan usage left\n\
/unpair — disconnect this account";

// ---------------------------------------------------------- the Bot API

#[derive(Debug, PartialEq, Eq)]
pub enum ApiError {
    /// The token is wrong or was revoked.
    Unauthorized,
    /// Another program is reading this bot's updates (or a webhook is set).
    Conflict,
    Other(String),
}

async fn call(token: &str, method: &str, body: Value, wait: Duration) -> Result<Value, ApiError> {
    let mut child = tokio::process::Command::new("/usr/bin/curl")
        .args(["-sS", "--connect-timeout", "10", "--max-time"])
        .arg(wait.as_secs().max(5).to_string())
        .args(["-K", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| ApiError::Other(format!("couldn't run curl: {e}")))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(curl_config(token, method, &body).as_bytes())
            .await
            .map_err(|e| ApiError::Other(e.to_string()))?;
    }
    let output = child
        .wait_with_output()
        .await
        .map_err(|e| ApiError::Other(e.to_string()))?;
    let reply: Value = serde_json::from_slice(&output.stdout).map_err(|_| {
        ApiError::Other(
            String::from_utf8_lossy(&output.stderr)
                .trim()
                .chars()
                .take(200)
                .collect::<String>()
                .replace(token, "<token>"),
        )
    })?;
    if reply.get("ok").and_then(Value::as_bool) == Some(true) {
        return Ok(reply.get("result").cloned().unwrap_or(Value::Null));
    }
    match reply.get("error_code").and_then(Value::as_i64) {
        Some(401) | Some(404) => Err(ApiError::Unauthorized),
        Some(409) => Err(ApiError::Conflict),
        _ => Err(ApiError::Other(
            reply
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("Telegram refused the request")
                .to_owned(),
        )),
    }
}

// ------------------------------------------------------------- keychain

async fn keychain_save(token: &str) -> Result<(), String> {
    if !valid_token(token) {
        return Err("That isn't a bot token.".into());
    }
    let mut child = tokio::process::Command::new("/usr/bin/security")
        .arg("-i")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        // The token's characters are safe inside quotes (checked above).
        let line = format!(
            "add-generic-password -U -a {KEYCHAIN_ACCOUNT} -s \"{KEYCHAIN_SERVICE}\" -w \"{token}\"\n"
        );
        stdin
            .write_all(line.as_bytes())
            .await
            .map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().await.map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err("The Keychain didn't accept the token.".into())
    }
}

async fn keychain_read() -> Option<String> {
    let out = tokio::process::Command::new("/usr/bin/security")
        .args([
            "find-generic-password",
            "-a",
            KEYCHAIN_ACCOUNT,
            "-s",
            KEYCHAIN_SERVICE,
            "-w",
        ])
        .output()
        .await
        .ok()?;
    let token = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (out.status.success() && valid_token(&token)).then_some(token)
}

async fn keychain_delete() {
    let _ = tokio::process::Command::new("/usr/bin/security")
        .args([
            "delete-generic-password",
            "-a",
            KEYCHAIN_ACCOUNT,
            "-s",
            KEYCHAIN_SERVICE,
        ])
        .output()
        .await;
}

// -------------------------------------------------------------- runtime

/// The remote's state for the REMOTE panel.
#[derive(Clone, Debug, Default, Serialize)]
pub struct RemoteView {
    connected: bool,
    bot: Option<String>,
    paired: Option<String>,
    code: Option<String>,
    code_expires_at: Option<i64>,
    polling: bool,
    notify: bool,
    allow_approvals: bool,
    last_error: Option<String>,
}

#[derive(Default)]
struct Inner {
    pairing: Option<Pairing>,
    polling: bool,
    last_error: Option<String>,
}

pub struct Remote {
    app: AppHandle,
    store: Arc<Store>,
    inner: Mutex<Inner>,
    stop: Mutex<Option<watch::Sender<bool>>>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn new_code() -> String {
    // Six digits from the OS random source.
    let mut buf = [0u8; 4];
    let ok = std::fs::File::open("/dev/urandom")
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut buf))
        .is_ok();
    let n = if ok {
        u32::from_le_bytes(buf)
    } else {
        u32::try_from(now_ms() % 1_000_000).unwrap_or(0)
    };
    format!("{:06}", n % 1_000_000)
}

impl Remote {
    pub fn new(app: AppHandle, store: Arc<Store>) -> Self {
        Remote {
            app,
            store,
            inner: Mutex::new(Inner::default()),
            stop: Mutex::new(None),
        }
    }

    fn setting(&self, key: &str) -> Option<String> {
        self.store.setting(key).ok().flatten()
    }

    fn flag(&self, key: &str, default: bool) -> bool {
        self.setting(key).map_or(default, |v| v == "1")
    }

    fn paired(&self) -> Option<Paired> {
        self.setting(K_PAIRED)
            .and_then(|j| serde_json::from_str(&j).ok())
    }

    fn changed(&self) {
        let _ = self.app.emit(REMOTE_EVENT, ());
    }

    pub fn view(&self) -> RemoteView {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let bot = self.setting(K_BOT);
        RemoteView {
            connected: bot.is_some(),
            bot,
            paired: self.paired().map(|p| p.name),
            code: inner.pairing.as_ref().map(|p| p.code.clone()),
            code_expires_at: inner.pairing.as_ref().map(|p| p.expires_at),
            polling: inner.polling,
            notify: self.flag(K_NOTIFY, true),
            allow_approvals: self.flag(K_APPROVALS, false),
            last_error: inner.last_error.clone(),
        }
    }

    fn set_error(&self, e: Option<String>) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .last_error = e;
        self.changed();
    }

    fn fresh_code(&self) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).pairing = Some(Pairing {
            code: new_code(),
            expires_at: now_ms() + CODE_MINUTES * 60_000,
            tries: 0,
        });
    }

    /// Starts again after a restart, if a bot was connected.
    pub async fn resume(self: &Arc<Self>) {
        if self.setting(K_BOT).is_none() {
            return;
        }
        match keychain_read().await {
            Some(token) => self.start(token),
            None => self.set_error(Some(
                "The bot token isn't in the Keychain any more. Connect again.".into(),
            )),
        }
    }

    /// Checks a token with Telegram, keeps it in the Keychain, makes a
    /// pairing code and starts listening.
    pub async fn connect(self: &Arc<Self>, token: &str) -> CmdResult<RemoteView> {
        let token = token.trim();
        if !valid_token(token) {
            return Err("That doesn't look like a bot token. It looks like 123456789:ABC… and comes from @BotFather.".into());
        }
        let me = call(token, "getMe", json!({}), Duration::from_secs(15))
            .await
            .map_err(|e| match e {
                ApiError::Unauthorized => "Telegram says this token isn't valid.".to_owned(),
                ApiError::Conflict => "Another program is using this bot.".to_owned(),
                ApiError::Other(m) => format!("Couldn't reach Telegram: {m}"),
            })?;
        let username = me
            .get("username")
            .and_then(Value::as_str)
            .ok_or("Telegram didn't return the bot's name.")?
            .to_owned();
        keychain_save(token).await?;
        self.stop_polling();
        self.store
            .set_setting(K_BOT, Some(&username))
            .map_err(|e| e.to_string())?;
        let _ = self.store.set_setting(K_PAIRED, None);
        let _ = self.store.set_setting(K_OFFSET, None);
        self.fresh_code();
        self.set_error(None);
        let _ = call(
            token,
            "setMyCommands",
            json!({ "commands": [
                { "command": "status", "description": "Screens, running work and usage" },
                { "command": "new", "description": "Start a new project: /new <request>" },
                { "command": "projects", "description": "Recent projects" },
                { "command": "use", "description": "Pick a project: /use N" },
                { "command": "screens", "description": "Agent screens" },
                { "command": "screen", "description": "Pick a screen: /screen N" },
                { "command": "stop", "description": "Stop running work" },
                { "command": "approvals", "description": "Answer agents' requests" },
                { "command": "remember", "description": "Add to memory: /remember <note>" },
                { "command": "recall", "description": "Search memory: /recall <words>" },
                { "command": "usage", "description": "Plan usage left" },
                { "command": "help", "description": "What I can do" },
                { "command": "unpair", "description": "Disconnect this account" }
            ]}),
            Duration::from_secs(15),
        )
        .await;
        self.start(token.to_owned());
        Ok(self.view())
    }

    /// A new pairing code (pairing again replaces the paired account).
    pub fn new_pairing(&self) -> RemoteView {
        self.fresh_code();
        self.changed();
        self.view()
    }

    pub fn set_options(&self, notify: bool, allow_approvals: bool) -> RemoteView {
        let _ = self
            .store
            .set_setting(K_NOTIFY, Some(if notify { "1" } else { "0" }));
        let _ = self
            .store
            .set_setting(K_APPROVALS, Some(if allow_approvals { "1" } else { "0" }));
        self.changed();
        self.view()
    }

    /// Stops listening, forgets the pairing and removes the token from the
    /// Keychain.
    pub async fn disconnect(&self) -> RemoteView {
        self.stop_polling();
        keychain_delete().await;
        for key in [K_BOT, K_PAIRED, K_OFFSET, K_PROJECT, K_SEAT] {
            let _ = self.store.set_setting(key, None);
        }
        {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.pairing = None;
            inner.last_error = None;
        }
        self.changed();
        self.view()
    }

    fn stop_polling(&self) {
        if let Some(tx) = self.stop.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = tx.send(true);
        }
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).polling = false;
    }

    fn start(self: &Arc<Self>, token: String) {
        self.stop_polling();
        let (tx, rx) = watch::channel(false);
        *self.stop.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).polling = true;
        let me = self.clone();
        let token2 = token.clone();
        let rx2 = rx.clone();
        tauri::async_runtime::spawn(async move { me.poll(token, rx).await });
        let me = self.clone();
        tauri::async_runtime::spawn(async move { me.watch(token2, rx2).await });
        self.changed();
    }

    async fn send(&self, token: &str, chat: i64, text: &str, buttons: Option<Value>) {
        let parts = chunks(text);
        let last = parts.len().saturating_sub(1);
        for (i, part) in parts.into_iter().enumerate() {
            let mut body =
                json!({ "chat_id": chat, "text": part, "disable_web_page_preview": true });
            if i == last {
                if let Some(b) = &buttons {
                    body["reply_markup"] = json!({ "inline_keyboard": b });
                }
            }
            let _ = call(token, "sendMessage", body, Duration::from_secs(20)).await;
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }

    /// Long-polls Telegram for messages until stopped.
    async fn poll(self: Arc<Self>, token: String, mut stop: watch::Receiver<bool>) {
        let _ = call(
            &token,
            "deleteWebhook",
            json!({ "drop_pending_updates": false }),
            Duration::from_secs(15),
        )
        .await;
        let mut backoff = 2u64;
        loop {
            if *stop.borrow() {
                break;
            }
            let offset: i64 = self
                .setting(K_OFFSET)
                .and_then(|o| o.parse().ok())
                .unwrap_or(0);
            let request = call(
                &token,
                "getUpdates",
                json!({ "offset": offset, "timeout": 25, "allowed_updates": ["message", "callback_query"] }),
                Duration::from_secs(40),
            );
            let result = tokio::select! {
                r = request => r,
                _ = stop.changed() => break,
            };
            match result {
                Ok(updates) => {
                    backoff = 2;
                    if self
                        .inner
                        .lock()
                        .map(|i| i.last_error.is_some())
                        .unwrap_or(false)
                    {
                        self.set_error(None);
                    }
                    for update in updates.as_array().cloned().unwrap_or_default() {
                        if let Some(id) = update.get("update_id").and_then(Value::as_i64) {
                            let _ = self
                                .store
                                .set_setting(K_OFFSET, Some(&(id + 1).to_string()));
                        }
                        self.handle(&token, &update).await;
                    }
                }
                Err(ApiError::Unauthorized) => {
                    self.set_error(Some("Telegram no longer accepts the bot token (it was changed or revoked). Connect again.".into()));
                    break;
                }
                Err(ApiError::Conflict) => {
                    self.set_error(Some("Another program is reading this bot's messages. Stop it, or make a new bot.".into()));
                    tokio::time::sleep(Duration::from_secs(30)).await;
                }
                Err(ApiError::Other(m)) => {
                    self.set_error(Some(format!(
                        "Can't reach Telegram right now ({m}). Retrying."
                    )));
                    tokio::time::sleep(Duration::from_secs(backoff)).await;
                    backoff = (backoff * 2).min(60);
                }
            }
        }
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).polling = false;
        self.changed();
    }

    async fn handle(&self, token: &str, update: &Value) {
        let paired = self.paired();
        if let Some(q) = update.get("callback_query") {
            let id = q.get("id").and_then(Value::as_str).unwrap_or_default();
            let user = q.pointer("/from/id").and_then(Value::as_i64);
            let chat = q.pointer("/message/chat/id").and_then(Value::as_i64);
            let _ = call(
                token,
                "answerCallbackQuery",
                json!({ "callback_query_id": id }),
                Duration::from_secs(10),
            )
            .await;
            if let (Some(p), Some(user), Some(chat)) = (paired, user, chat) {
                // The same check as typed messages: the paired account, in
                // the paired private chat.
                if user == p.user_id && chat == p.chat_id {
                    let data = q.get("data").and_then(Value::as_str).unwrap_or_default();
                    let reply = self.button(data).await;
                    self.send(token, p.chat_id, &reply, None).await;
                }
            }
            return;
        }
        let Some(m) = update.get("message") else {
            return;
        };
        let sender = Sender {
            chat_id: m.pointer("/chat/id").and_then(Value::as_i64).unwrap_or(0),
            user_id: m.pointer("/from/id").and_then(Value::as_i64).unwrap_or(-1),
            private: m.pointer("/chat/type").and_then(Value::as_str) == Some("private"),
            name: m
                .pointer("/from/first_name")
                .and_then(Value::as_str)
                .unwrap_or("you")
                .to_owned(),
        };
        let text = m.get("text").and_then(Value::as_str).unwrap_or_default();
        let decision = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            gate(&sender, text, paired.as_ref(), &mut inner.pairing, now_ms())
        };
        match decision {
            Gate::Ignore => {}
            Gate::Reply(r) => self.send(token, sender.chat_id, &r, None).await,
            Gate::Pair(p) => {
                if let Ok(json) = serde_json::to_string(&p) {
                    let _ = self.store.set_setting(K_PAIRED, Some(&json));
                }
                self.changed();
                self.send(
                    token,
                    p.chat_id,
                    &format!(
                        "Paired, {}. Continuum will only listen to you here.\n\n{HELP}",
                        p.name
                    ),
                    None,
                )
                .await;
            }
            Gate::Run(c) => {
                let (reply, buttons) = self.run(c).await;
                self.send(token, sender.chat_id, &reply, buttons).await;
            }
        }
    }

    /// Does what a command asks; returns the reply and any buttons.
    async fn run(&self, command: Command) -> (String, Option<Value>) {
        let state = self.app.state::<AppState>();
        let seats = state.store.seats().unwrap_or_default();
        let current_seat = self
            .setting(K_SEAT)
            .and_then(|id| seats.iter().find(|s| s.id == id).cloned())
            .or_else(|| seats.first().cloned());
        let projects = {
            let mut p = state.store.list_projects().unwrap_or_default();
            p.sort_by_key(|x| std::cmp::Reverse(x.created_at));
            p
        };
        match command {
            Command::Help | Command::Unknown(_) => (HELP.to_owned(), None),
            Command::Status => {
                let tasks = state.store.desk_tasks().unwrap_or_default();
                let running: Vec<String> = tasks
                    .iter()
                    .filter(|t| matches!(t.state.as_str(), "running" | "queued" | "routing"))
                    .map(|t| {
                        let label = seats
                            .iter()
                            .find(|s| Some(&s.id) == t.seat_id.as_ref())
                            .map_or(t.agent.clone(), |s| s.label.clone());
                        format!("• {label}: {}", short(&t.request, 70))
                    })
                    .collect();
                let screens: Vec<String> = seats
                    .iter()
                    .map(|s| {
                        format!(
                            "• {} ({}{})",
                            s.label,
                            if s.agent == "codex" {
                                "Codex"
                            } else {
                                "Claude"
                            },
                            s.model
                                .as_deref()
                                .map(|m| format!(" · {m}"))
                                .unwrap_or_default()
                        )
                    })
                    .collect();
                let project = self
                    .setting(K_PROJECT)
                    .and_then(|id| projects.iter().find(|p| p.id.as_str() == id))
                    .map_or("none (your next message starts one)".to_owned(), |p| {
                        p.name.clone()
                    });
                (
                    format!(
                        "Project: {project}\nScreen: {}\n\nRunning ({}):\n{}\n\nScreens:\n{}",
                        current_seat
                            .as_ref()
                            .map_or("—".to_owned(), |s| s.label.clone()),
                        running.len(),
                        if running.is_empty() {
                            "nothing".to_owned()
                        } else {
                            running.join("\n")
                        },
                        if screens.is_empty() {
                            "none".to_owned()
                        } else {
                            screens.join("\n")
                        },
                    ),
                    None,
                )
            }
            Command::Projects => {
                let list: Vec<String> = projects
                    .iter()
                    .take(10)
                    .enumerate()
                    .map(|(i, p)| format!("{}. {}", i + 1, p.name))
                    .collect();
                if list.is_empty() {
                    ("No projects yet. /new <request> starts one.".into(), None)
                } else {
                    (
                        format!(
                            "Recent projects:\n{}\n\n/use N to pick one.",
                            list.join("\n")
                        ),
                        None,
                    )
                }
            }
            Command::Use(n) => match projects.get(n - 1) {
                Some(p) => {
                    let _ = self.store.set_setting(K_PROJECT, Some(p.id.as_str()));
                    (format!("Now sending to {}.", p.name), None)
                }
                None => ("No project with that number. Send /projects.".into(), None),
            },
            Command::Screens => {
                let list: Vec<String> = seats
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        format!(
                            "{}. {} ({})",
                            i + 1,
                            s.label,
                            if s.agent == "codex" {
                                "Codex"
                            } else {
                                "Claude"
                            }
                        )
                    })
                    .collect();
                (
                    format!("Screens:\n{}\n\n/screen N to pick one.", list.join("\n")),
                    None,
                )
            }
            Command::Screen(n) => match seats.get(n - 1) {
                Some(s) => {
                    let _ = self.store.set_setting(K_SEAT, Some(&s.id));
                    (format!("Using {}.", s.label), None)
                }
                None => ("No screen with that number. Send /screens.".into(), None),
            },
            Command::New(request) => {
                let start = crate::chat::ChatStart {
                    request: request.clone(),
                    stack: None,
                    other_stack: None,
                    skills: Vec::new(),
                    agent: current_seat
                        .as_ref()
                        .map_or("codex".to_owned(), |s| s.agent.clone()),
                    role_id: current_seat.as_ref().and_then(|s| s.role_id.clone()),
                    team: false,
                    seat_id: current_seat.as_ref().map(|s| s.id.clone()),
                    roles: Vec::new(),
                    inputs: Vec::new(),
                };
                match crate::chat::start_chat(self.app.clone(), state, start) {
                    Ok(p) => {
                        let _ = self.store.set_setting(K_PROJECT, Some(&p.id));
                        (
                            format!("Started “{}”. I'll tell you when it's done.", p.name),
                            None,
                        )
                    }
                    Err(e) => (format!("Couldn't start it: {e}"), None),
                }
            }
            Command::Text(text) => {
                let Some(project) = self
                    .setting(K_PROJECT)
                    .filter(|id| projects.iter().any(|p| p.id.as_str() == id))
                else {
                    return Box::pin(self.run(Command::New(text))).await;
                };
                let (agent, role, seat) = match &current_seat {
                    Some(s) => (s.agent.clone(), s.role_id.clone(), Some(s.id.clone())),
                    None => ("auto".to_owned(), None, None),
                };
                match crate::commands::send_to_project(
                    &state,
                    &project,
                    &text,
                    &agent,
                    role.as_deref(),
                    seat.as_deref(),
                ) {
                    Ok(_) => ("Sent. I'll tell you when it's done.".into(), None),
                    Err(e) => (format!("Couldn't send it: {e}"), None),
                }
            }
            Command::Stop => {
                let tasks = state.store.desk_tasks().unwrap_or_default();
                let mut buttons: Vec<Value> = tasks
                    .iter()
                    .filter(|t| matches!(t.state.as_str(), "running" | "queued"))
                    .take(8)
                    .map(|t| json!([{ "text": format!("■ {}", short(&t.request, 40)), "callback_data": format!("sd:{}", t.id) }]))
                    .collect();
                for p in projects.iter().take(20) {
                    for t in state.store.tasks_for_project(&p.id).unwrap_or_default() {
                        if buttons.len() < 8
                            && matches!(
                                t.state,
                                continuum_core::task::TaskState::Running
                                    | continuum_core::task::TaskState::Queued
                            )
                        {
                            buttons.push(json!([{ "text": format!("■ {}: {}", p.name, short(&t.spec.objective, 30)), "callback_data": format!("sp:{}", t.id) }]));
                        }
                    }
                }
                buttons.retain(|b| {
                    b.pointer("/0/callback_data")
                        .and_then(Value::as_str)
                        .is_some_and(|d| d.len() <= 64)
                });
                if buttons.is_empty() {
                    ("Nothing is running.".into(), None)
                } else {
                    ("Stop which?".into(), Some(Value::Array(buttons)))
                }
            }
            Command::Approvals => {
                if !self.flag(K_APPROVALS, false) {
                    return ("Answering approvals from Telegram is off. Turn it on in Continuum → REMOTE.".into(), None);
                }
                let waiting = state.resolver.waiting();
                if waiting.is_empty() {
                    return ("No approvals waiting.".into(), None);
                }
                let mut text = String::from("Waiting for you:\n");
                let mut buttons = Vec::new();
                for (i, a) in waiting.iter().take(5).enumerate() {
                    text.push_str(&format!(
                        "\n{}. {}\n{}\n",
                        i + 1,
                        short(&a.action, 300),
                        short(&a.rationale, 200)
                    ));
                    let approve = format!("aa:{}", a.request_id);
                    let deny = format!("ad:{}", a.request_id);
                    if approve.len() <= 64 {
                        buttons.push(json!([
                            { "text": format!("✓ Approve {}", i + 1), "callback_data": approve },
                            { "text": format!("✕ Deny {}", i + 1), "callback_data": deny }
                        ]));
                    }
                }
                (text, Some(Value::Array(buttons)))
            }
            Command::Remember(note) => {
                let (kind, text) = match note.split_once(':') {
                    Some((k, t)) if continuum_core::memory::KINDS[..4].contains(&k.trim()) => {
                        (k.trim().to_owned(), t.trim().to_owned())
                    }
                    _ => ("preference".to_owned(), note.clone()),
                };
                match state
                    .store
                    .remember("global", &kind, &text, "you · Telegram")
                {
                    Ok(r) if r.merged => ("Already remembered; noted again.".into(), None),
                    Ok(_) => (format!("Remembered ({kind})."), None),
                    Err(e) => (format!("Couldn't remember it: {e}"), None),
                }
            }
            Command::Recall(query) => {
                let hits = state
                    .store
                    .memories(MemoryQuery {
                        text: Some(&query),
                        scope: None,
                        limit: 6,
                    })
                    .unwrap_or_default();
                if hits.is_empty() {
                    ("Nothing in memory matches.".into(), None)
                } else {
                    (
                        hits.iter()
                            .map(|m| format!("• {}: {}", m.kind, short(&m.text, 300)))
                            .collect::<Vec<_>>()
                            .join("\n"),
                        None,
                    )
                }
            }
            Command::Usage => {
                let fmt = |r: Result<Vec<continuum_core::UsageWindowReading>, String>| match r {
                    Ok(list) => list
                        .iter()
                        .filter_map(|w| {
                            w.used_percent
                                .map(|p| format!("{} {:.0}% used", w.window.replace('_', " "), p))
                        })
                        .collect::<Vec<_>>()
                        .join(", "),
                    Err(e) => format!("unknown ({})", short(&e, 60)),
                };
                let codex = fmt(state.codex.read_usage().await);
                let claude = fmt(state.claude.read_usage().await);
                (format!("Codex: {codex}\nClaude: {claude}"), None)
            }
            Command::Unpair => {
                let _ = self.store.set_setting(K_PAIRED, None);
                self.changed();
                (
                    "Unpaired. Make a new code in Continuum → REMOTE to pair again.".into(),
                    None,
                )
            }
            Command::Pair(_) => ("You're already paired.".into(), None),
        }
    }

    /// A button press (stop a task, answer an approval).
    async fn button(&self, data: &str) -> String {
        let state = self.app.state::<AppState>();
        let Some((kind, id)) = data.split_once(':') else {
            return "That button is out of date.".into();
        };
        match kind {
            "sd" => match state.desk.cancel(id, "Stopped from Telegram") {
                Ok(true) => "Stopped.".into(),
                Ok(false) => "It had already finished.".into(),
                Err(e) => format!("Couldn't stop it: {e}"),
            },
            "sp" => match state.orchestrator.cancel(&continuum_core::TaskId::new(id)) {
                Ok(true) => "Stopping.".into(),
                Ok(false) => "It had already finished.".into(),
                Err(e) => format!("Couldn't stop it: {e}"),
            },
            "aa" | "ad" => {
                if !self.flag(K_APPROVALS, false) {
                    return "Answering approvals from Telegram is off.".into();
                }
                let approve = kind == "aa";
                let done = state.resolver.answer(
                    id,
                    continuum_core::UserDecision {
                        decision: if approve {
                            continuum_core::Decision::Approve
                        } else {
                            continuum_core::Decision::Deny
                        },
                        scope: continuum_core::GrantScope::Once,
                    },
                );
                match (done, approve) {
                    (true, true) => "Approved once.".into(),
                    (true, false) => "Denied.".into(),
                    (false, _) => "That request was already answered.".into(),
                }
            }
            _ => "That button is out of date.".into(),
        }
    }

    /// Takes a snapshot of work to report on: only work changed in the last
    /// two days (one query each), so watching stays cheap with many
    /// projects.
    fn snapshot(&self) -> Snapshot {
        const WINDOW_MS: i64 = 2 * 24 * 60 * 60 * 1000;
        let state = self.app.state::<AppState>();
        let since = now_ms() - WINDOW_MS;
        let seats = state.store.seats().unwrap_or_default();
        let mut snap = Snapshot::default();
        for t in state
            .store
            .desk_tasks_updated_since(since)
            .unwrap_or_default()
        {
            let label = seats
                .iter()
                .find(|s| Some(&s.id) == t.seat_id.as_ref())
                .map_or(t.agent.clone(), |s| s.label.clone());
            let result = t.result.clone().or(t.detail.clone()).unwrap_or_default();
            snap.tasks.insert(
                t.id.clone(),
                (t.state.clone(), label, t.request.clone(), result),
            );
        }
        let projects = state.store.list_projects().unwrap_or_default();
        for t in state.store.tasks_updated_since(since).unwrap_or_default() {
            let s = match t.state {
                continuum_core::task::TaskState::Completed => "completed",
                continuum_core::task::TaskState::Failed => "failed",
                continuum_core::task::TaskState::AwaitingApproval => "awaiting_approval",
                continuum_core::task::TaskState::Cancelled => "cancelled",
                _ => "running",
            };
            let name = projects
                .iter()
                .find(|p| p.id == t.project_id)
                .map_or("A project".to_owned(), |p| p.name.clone());
            snap.tasks.insert(
                t.id.to_string(),
                (s.to_owned(), name, t.spec.objective.clone(), String::new()),
            );
        }
        snap.approvals = state
            .resolver
            .waiting()
            .into_iter()
            .map(|a| a.request_id)
            .collect();
        snap
    }

    /// Tells the paired account when work finishes, fails or needs them.
    async fn watch(self: Arc<Self>, token: String, mut stop: watch::Receiver<bool>) {
        let mut last = self.snapshot();
        loop {
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(6)) => {}
                _ = stop.changed() => break,
            }
            if *stop.borrow() {
                break;
            }
            let now = self.snapshot();
            if let Some(p) = self.paired().filter(|_| self.flag(K_NOTIFY, true)) {
                for line in changes(&last, &now) {
                    self.send(&token, p.chat_id, &line, None).await;
                }
            }
            last = now;
        }
    }
}

// ------------------------------------------------------------- commands

#[tauri::command]
pub fn remote_status(state: tauri::State<'_, AppState>) -> RemoteView {
    state.remote.view()
}

#[tauri::command]
pub async fn remote_connect(
    state: tauri::State<'_, AppState>,
    token: String,
) -> CmdResult<RemoteView> {
    state.remote.connect(&token).await
}

#[tauri::command]
pub fn remote_new_code(state: tauri::State<'_, AppState>) -> RemoteView {
    state.remote.new_pairing()
}

#[tauri::command]
pub fn remote_options(
    state: tauri::State<'_, AppState>,
    notify: bool,
    allow_approvals: bool,
) -> RemoteView {
    state.remote.set_options(notify, allow_approvals)
}

#[tauri::command]
pub async fn remote_disconnect(state: tauri::State<'_, AppState>) -> CmdResult<RemoteView> {
    Ok(state.remote.disconnect().await)
}

/// Opens Telegram in the browser: @BotFather, or the user's bot (with the
/// pairing code, so pressing Start pairs). The address is built here, never
/// taken from the page.
#[tauri::command]
pub async fn remote_open(state: tauri::State<'_, AppState>, target: String) -> CmdResult<()> {
    let url = match target.as_str() {
        "botfather" => "https://t.me/BotFather".to_owned(),
        "bot" => {
            let view = state.remote.view();
            let bot = view.bot.ok_or("No bot is connected.")?;
            if !bot.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return Err("The bot's name looks wrong.".into());
            }
            match view.code.filter(|_| view.paired.is_none()) {
                Some(code) => format!("https://t.me/{bot}?start={code}"),
                None => format!("https://t.me/{bot}"),
            }
        }
        _ => return Err("Unknown link.".into()),
    };
    tokio::process::Command::new("/usr/bin/open")
        .arg(&url)
        .status()
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const TOKEN: &str = "123456789:AAH4fake_token_value-for_tests_only_x";

    fn me(user: i64) -> Sender {
        Sender {
            chat_id: user,
            user_id: user,
            private: true,
            name: "Sam".into(),
        }
    }

    #[test]
    fn tokens_are_checked_before_anything_is_sent() {
        assert!(valid_token(TOKEN));
        for bad in [
            "",
            "123:short",
            "abc:AAH4fake_token_value-for_tests_only_x",
            "123456789:has space in it padded out to length",
            "123456789:AAH4fake\"; rm -rf ~ #padding-padding-pad",
        ] {
            assert!(!valid_token(bad), "{bad}");
        }
    }

    #[test]
    fn commands_are_parsed_with_or_without_the_bot_name() {
        assert_eq!(parse("/status@ContinuumBot"), Command::Status);
        assert_eq!(
            parse("/new make a coffee site"),
            Command::New("make a coffee site".into())
        );
        assert_eq!(parse("/use 2"), Command::Use(2));
        assert!(matches!(parse("/use zero"), Command::Unknown(_)));
        assert_eq!(parse("/start 123456"), Command::Pair("123456".into()));
        assert_eq!(
            parse("fix the header"),
            Command::Text("fix the header".into())
        );
        assert!(matches!(parse("/new"), Command::Unknown(_)));
    }

    #[test]
    fn only_the_right_code_pairs_and_only_the_paired_account_is_obeyed() {
        let now = 1_000_000;
        let mut pairing = Some(Pairing {
            code: "482913".into(),
            expires_at: now + 600_000,
            tries: 0,
        });
        // Group chats are ignored even with the right code.
        let group = Sender {
            private: false,
            ..me(7)
        };
        assert_eq!(
            gate(&group, "/pair 482913", None, &mut pairing, now),
            Gate::Ignore
        );
        // Anything but a pairing attempt is ignored before pairing.
        assert_eq!(
            gate(&me(7), "/status", None, &mut pairing, now),
            Gate::Ignore
        );
        // A wrong code costs a try.
        assert!(
            matches!(gate(&me(7), "/pair 000000", None, &mut pairing, now), Gate::Reply(r) if r.contains("4 tries left"))
        );
        // The right code pairs that account and uses the code up.
        let paired = match gate(&me(7), "/pair 482913", None, &mut pairing, now) {
            Gate::Pair(p) => p,
            other => panic!("{other:?}"),
        };
        assert_eq!((paired.user_id, paired.chat_id), (7, 7));
        assert!(pairing.is_none());
        // After pairing: the account is obeyed, everyone else ignored.
        assert_eq!(
            gate(&me(7), "/status", Some(&paired), &mut pairing, now),
            Gate::Run(Command::Status)
        );
        assert_eq!(
            gate(&me(8), "/status", Some(&paired), &mut pairing, now),
            Gate::Ignore
        );
        let other_chat = Sender {
            chat_id: 99,
            ..me(7)
        };
        assert_eq!(
            gate(&other_chat, "/status", Some(&paired), &mut pairing, now),
            Gate::Ignore
        );
    }

    #[test]
    fn codes_expire_and_run_out_of_tries() {
        let now = 1_000_000;
        let mut pairing = Some(Pairing {
            code: "111111".into(),
            expires_at: now - 1,
            tries: 0,
        });
        assert!(
            matches!(gate(&me(1), "/pair 111111", None, &mut pairing, now), Gate::Reply(r) if r.contains("expired"))
        );
        assert!(pairing.is_none());
        let mut pairing = Some(Pairing {
            code: "222222".into(),
            expires_at: now + 1000,
            tries: 0,
        });
        for _ in 0..4 {
            gate(&me(1), "/pair 999999", None, &mut pairing, now);
        }
        assert!(
            matches!(gate(&me(1), "/pair 999999", None, &mut pairing, now), Gate::Reply(r) if r.contains("Too many"))
        );
        assert!(pairing.is_none(), "the code is gone");
        assert!(
            matches!(gate(&me(1), "/pair 222222", None, &mut pairing, now), Gate::Reply(r) if r.contains("pairing code first"))
        );
    }

    #[test]
    fn long_replies_are_split_for_telegram() {
        let text = (0..400)
            .map(|i| format!("line {i} with some words"))
            .collect::<Vec<_>>()
            .join("\n");
        let parts = chunks(&text);
        assert!(parts.len() >= 3);
        assert!(parts.iter().all(|p| p.chars().count() <= MAX_MESSAGE));
        assert_eq!(parts.join("\n"), text);
        assert_eq!(chunks(""), vec![String::new()]);
    }

    #[test]
    fn the_curl_request_escapes_everything_and_keeps_the_token_off_the_command_line() {
        let cfg = curl_config(
            TOKEN,
            "sendMessage",
            &json!({ "chat_id": 1, "text": "a \"quote\"\nand \\ slash" }),
        );
        assert!(cfg.starts_with(&format!(
            "url = \"https://api.telegram.org/bot{TOKEN}/sendMessage\"\n"
        )));
        assert!(
            cfg.contains(
                r#"data-binary = "{\"chat_id\":1,\"text\":\"a \\\"quote\\\"\\nand \\\\ slash\"}""#
            ),
            "{cfg}"
        );
        assert_eq!(
            cfg.lines().count(),
            3,
            "one value per line, no raw newlines"
        );
    }

    #[test]
    fn notifications_report_only_real_changes() {
        let t = |state: &str| {
            (
                state.to_owned(),
                "Claude".to_owned(),
                "build the menu".to_owned(),
                "Done: menu.html".to_owned(),
            )
        };
        let mut before = Snapshot::default();
        before.tasks.insert("a".into(), t("running"));
        before.tasks.insert("b".into(), t("completed"));
        let mut after = before.clone();
        after.tasks.insert("a".into(), t("completed"));
        after.approvals.insert("r1".into());
        let lines = changes(&before, &after);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines
            .iter()
            .any(|l| l.starts_with("✅ Claude finished: build the menu")));
        assert!(lines.iter().any(|l| l.contains("1 approval request")));
        assert!(changes(&after, &after).is_empty());
        // A task that was already finished before doesn't re-announce.
        let mut later = after.clone();
        later.tasks.insert("b".into(), t("failed"));
        assert!(changes(&after, &later).is_empty());
    }
}
