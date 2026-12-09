//! Minimal JSON-RPC 2.0 client over newline-delimited stdio, as spoken by
//! `codex app-server`.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStdin, ChildStdout};
use tokio::sync::{mpsc, oneshot, Mutex};

/// A message the server sent on its own initiative.
#[derive(Debug)]
pub enum Incoming {
    Notification {
        method: String,
        params: Value,
    },
    /// The server asks us something (approvals) and waits for a response.
    Request {
        id: Value,
        method: String,
        params: Value,
    },
}

type Pending = Arc<Mutex<HashMap<i64, oneshot::Sender<Result<Value, String>>>>>;

pub struct RpcClient {
    stdin: Mutex<ChildStdin>,
    next_id: AtomicI64,
    pending: Pending,
}

impl RpcClient {
    /// Starts reading `stdout`. Notifications and server requests arrive on the
    /// returned channel, which closes when the process exits.
    pub fn start(stdin: ChildStdin, stdout: ChildStdout) -> (Arc<Self>, mpsc::Receiver<Incoming>) {
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let (tx, rx) = mpsc::channel(256);
        let reader_pending = Arc::clone(&pending);
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                let method = msg.get("method").and_then(Value::as_str).map(str::to_owned);
                let id = msg.get("id").cloned();
                match (method, id) {
                    (Some(method), Some(id)) => {
                        let params = msg.get("params").cloned().unwrap_or(Value::Null);
                        if tx
                            .send(Incoming::Request { id, method, params })
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                    (Some(method), None) => {
                        let params = msg.get("params").cloned().unwrap_or(Value::Null);
                        if tx
                            .send(Incoming::Notification { method, params })
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                    (None, Some(id)) => {
                        let Some(id) = id.as_i64() else { continue };
                        if let Some(waiter) = reader_pending.lock().await.remove(&id) {
                            let result = match msg.get("error") {
                                Some(err) => Err(err
                                    .get("message")
                                    .and_then(Value::as_str)
                                    .unwrap_or("unknown error")
                                    .to_owned()),
                                None => Ok(msg.get("result").cloned().unwrap_or(Value::Null)),
                            };
                            let _ = waiter.send(result);
                        }
                    }
                    (None, None) => {}
                }
            }
            // Process gone: fail every outstanding request.
            for (_, waiter) in reader_pending.lock().await.drain() {
                let _ = waiter.send(Err("codex app-server exited".into()));
            }
        });
        (
            Arc::new(Self {
                stdin: Mutex::new(stdin),
                next_id: AtomicI64::new(1),
                pending,
            }),
            rx,
        )
    }

    async fn write(&self, message: &Value) -> Result<(), String> {
        let mut line = serde_json::to_string(message).map_err(|e| e.to_string())?;
        line.push('\n');
        let mut stdin = self.stdin.lock().await;
        stdin
            .write_all(line.as_bytes())
            .await
            .map_err(|e| e.to_string())?;
        stdin.flush().await.map_err(|e| e.to_string())
    }

    pub async fn request(&self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, tx);
        self.write(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
            .await?;
        match tokio::time::timeout(Duration::from_secs(120), rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err("request dropped".into()),
            Err(_) => Err(format!("`{method}` timed out")),
        }
    }

    pub async fn notify(&self, method: &str, params: Option<Value>) -> Result<(), String> {
        let mut msg = json!({ "jsonrpc": "2.0", "method": method });
        if let Some(params) = params {
            msg["params"] = params;
        }
        self.write(&msg).await
    }

    pub async fn respond(&self, id: Value, result: Value) -> Result<(), String> {
        self.write(&json!({ "jsonrpc": "2.0", "id": id, "result": result }))
            .await
    }

    pub async fn respond_error(&self, id: Value, message: &str) -> Result<(), String> {
        self.write(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": message }
        }))
        .await
    }
}
