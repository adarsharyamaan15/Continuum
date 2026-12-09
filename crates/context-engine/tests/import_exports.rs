use continuum_context::import::{parse_conversations, read_export, ExportSource};
use std::io::Write;
use std::path::PathBuf;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

#[test]
fn reads_chatgpt_export_following_the_active_branch() {
    let convs = read_export(&fixture("chatgpt_conversations.json")).expect("parse");
    assert_eq!(convs.len(), 1, "empty conversations are skipped");
    let c = &convs[0];
    assert_eq!(c.source, ExportSource::Chatgpt);
    assert_eq!(c.title, "Shop backend plan");
    assert_eq!(c.created.as_deref(), Some("2025-12-06"));
    let texts: Vec<&str> = c.messages.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(
        texts,
        vec![
            "Plan a Rust backend for my shop with Stripe payments.",
            "Use Axum, SQLx and Stripe Checkout.",
            "Great, also add order emails."
        ]
    );
    assert!(c.transcript().starts_with("User: Plan a Rust backend"));
    assert!(c.transcript().contains("ChatGPT: Use Axum"));
}

#[test]
fn reads_claude_export_including_content_blocks() {
    let convs = read_export(&fixture("claude_conversations.json")).expect("parse");
    assert_eq!(convs.len(), 1);
    assert_eq!(convs[0].source, ExportSource::Claude);
    assert_eq!(convs[0].created.as_deref(), Some("2026-11-20"));
    assert_eq!(convs[0].messages[1].text, "Fresh beans, every week.");
}

#[test]
fn reads_conversations_json_inside_a_zip() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = dir.path().join("export.zip");
    let file = std::fs::File::create(&path).expect("create");
    let mut zip = zip::ZipWriter::new(file);
    zip.start_file("chat.html", zip::write::SimpleFileOptions::default())
        .expect("start");
    zip.write_all(b"<html></html>").expect("write");
    zip.start_file(
        "conversations.json",
        zip::write::SimpleFileOptions::default(),
    )
    .expect("start");
    zip.write_all(&std::fs::read(fixture("claude_conversations.json")).expect("read"))
        .expect("write");
    zip.finish().expect("finish");
    assert_eq!(read_export(&path).expect("zip").len(), 1);
}

#[test]
fn rejects_unknown_formats() {
    assert!(parse_conversations("{\"a\":1}").is_err());
    assert!(parse_conversations("[{\"foo\":1}]").is_err());
    assert!(parse_conversations("not json").is_err());
    assert!(parse_conversations("[]").expect("empty").is_empty());
}
