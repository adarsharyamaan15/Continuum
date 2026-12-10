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

// ------------------------------------------------------ adversarial inputs
//
// All inputs are tiny and synthetic; limits are lowered per test so the
// behaviour at each boundary is exercised without large files.

use continuum_context::import::{read_export_with_limits, ImportError, ImportLimits};
use std::path::Path;

fn zip_with(dir: &Path, entries: &[(&str, &[u8])]) -> PathBuf {
    let path = dir.join("export.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).expect("create"));
    for (name, data) in entries {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .expect("start");
        zip.write_all(data).expect("write");
    }
    zip.finish().expect("finish");
    path
}

fn json_file(dir: &Path, body: &str) -> PathBuf {
    let path = dir.join("conversations.json");
    std::fs::write(&path, body).expect("write");
    path
}

fn claude_conv(n_messages: usize, text: &str) -> String {
    let msgs: Vec<String> = (0..n_messages)
        .map(|_| format!(r#"{{"sender":"human","text":"{text}"}}"#))
        .collect();
    format!(
        r#"{{"uuid":"u","name":"t","chat_messages":[{}]}}"#,
        msgs.join(",")
    )
}

fn tight() -> ImportLimits {
    ImportLimits {
        max_input_bytes: 1024 * 1024,
        max_archive_entries: 10,
        max_json_bytes: 64 * 1024,
        max_conversations: 5,
        max_messages_per_conversation: 5,
        max_tree_nodes: 50,
        max_message_chars: 100,
        max_transcript_chars: 300,
        max_title_chars: 20,
    }
}

#[test]
fn zip_bomb_is_rejected_before_it_is_expanded() {
    // 4 MB of whitespace compresses to a few KB.
    let dir = tempfile::tempdir().expect("tmp");
    let bomb = format!("[{}]", " ".repeat(4 * 1024 * 1024));
    let path = zip_with(dir.path(), &[("conversations.json", bomb.as_bytes())]);
    assert!(
        std::fs::metadata(&path).expect("meta").len() < 64 * 1024,
        "fixture must stay small"
    );
    let err = read_export_with_limits(&path, &tight()).expect_err("must fail");
    assert!(
        matches!(err, ImportError::DecompressedTooLarge { .. }),
        "{err}"
    );
}

#[test]
fn decompressed_size_is_enforced_while_reading_not_from_metadata() {
    // A plain JSON file has no size metadata at all: only the streaming
    // counter can stop it.
    let dir = tempfile::tempdir().expect("tmp");
    let path = json_file(dir.path(), &format!("[{}]", " ".repeat(100 * 1024)));
    let err = read_export_with_limits(&path, &tight()).expect_err("must fail");
    assert!(
        matches!(err, ImportError::DecompressedTooLarge { .. }),
        "{err}"
    );
}

#[test]
fn oversized_input_file_is_rejected_up_front() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = json_file(dir.path(), &" ".repeat(4096));
    let limits = ImportLimits {
        max_input_bytes: 1024,
        ..tight()
    };
    assert!(matches!(
        read_export_with_limits(&path, &limits),
        Err(ImportError::InputTooLarge { .. })
    ));
}

#[test]
fn archive_with_too_many_entries_is_rejected() {
    let dir = tempfile::tempdir().expect("tmp");
    let names: Vec<String> = (0..11).map(|i| format!("file{i}.txt")).collect();
    let entries: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), b"x" as &[u8])).collect();
    let path = zip_with(dir.path(), &entries);
    assert!(matches!(
        read_export_with_limits(&path, &tight()),
        Err(ImportError::TooManyEntries { .. })
    ));
}

#[test]
fn unsafe_entry_paths_and_links_are_refused() {
    for name in [
        "../conversations.json",
        "a/../../conversations.json",
        "/conversations.json",
    ] {
        let dir = tempfile::tempdir().expect("tmp");
        let path = zip_with(dir.path(), &[(name, b"[]")]);
        let result = read_export_with_limits(&path, &tight());
        assert!(
            matches!(result, Err(ImportError::UnsafeEntry(_))),
            "{name} was accepted: {result:?}"
        );
    }
    let dir = tempfile::tempdir().expect("tmp");
    let path = dir.path().join("link.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).expect("create"));
    zip.add_symlink(
        "conversations.json",
        "/etc/passwd",
        zip::write::SimpleFileOptions::default(),
    )
    .expect("symlink");
    zip.finish().expect("finish");
    assert!(matches!(
        read_export_with_limits(&path, &tight()),
        Err(ImportError::UnsafeEntry(_))
    ));
}

#[test]
fn directory_named_like_the_export_is_not_read() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = dir.path().join("dir.zip");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).expect("create"));
    zip.add_directory(
        "conversations.json/",
        zip::write::SimpleFileOptions::default(),
    )
    .expect("dir");
    zip.finish().expect("finish");
    assert!(matches!(
        read_export_with_limits(&path, &tight()),
        Err(ImportError::MissingConversations)
    ));
}

#[test]
fn two_candidate_files_are_ambiguous() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = zip_with(
        dir.path(),
        &[
            ("a/conversations.json", b"[]"),
            ("b/conversations.json", b"[]"),
        ],
    );
    assert!(matches!(
        read_export_with_limits(&path, &tight()),
        Err(ImportError::AmbiguousConversations)
    ));
}

#[test]
fn deeply_nested_json_is_an_error_not_a_crash() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = json_file(dir.path(), &"[".repeat(20_000));
    assert!(matches!(
        read_export_with_limits(&path, &tight()),
        Err(ImportError::TooDeep)
    ));
}

#[test]
fn conversation_and_message_counts_are_capped() {
    let dir = tempfile::tempdir().expect("tmp");
    let six: Vec<String> = (0..6).map(|_| claude_conv(1, "hi")).collect();
    let path = json_file(dir.path(), &format!("[{}]", six.join(",")));
    assert!(matches!(
        read_export_with_limits(&path, &tight()),
        Err(ImportError::TooManyConversations { limit: 5 })
    ));
    let path = json_file(dir.path(), &format!("[{}]", claude_conv(6, "hi")));
    assert!(matches!(
        read_export_with_limits(&path, &tight()),
        Err(ImportError::TooManyMessages { limit: 5 })
    ));
}

#[test]
fn long_text_is_truncated_visibly() {
    let dir = tempfile::tempdir().expect("tmp");
    let long = "a".repeat(500);
    let path = json_file(dir.path(), &format!("[{}]", claude_conv(3, &long)));
    let convs = read_export_with_limits(&path, &tight()).expect("parse");
    let text = &convs[0].messages[0].text;
    assert!(text.starts_with(&"a".repeat(100)));
    assert!(text.contains("truncated by Continuum"));
    assert!(convs[0]
        .transcript_with_limit(300)
        .contains("truncated by Continuum"));
}

#[test]
fn cyclic_chatgpt_tree_terminates() {
    let dir = tempfile::tempdir().expect("tmp");
    let conv = r#"[{"title":"loop","current_node":"a","mapping":{
        "a":{"parent":"b","message":{"author":{"role":"user"},"content":{"parts":["hi"]}}},
        "b":{"parent":"a","message":{"author":{"role":"assistant"},"content":{"parts":["yo"]}}}}}]"#;
    let path = json_file(dir.path(), conv);
    let convs = read_export_with_limits(&path, &tight()).expect("parse");
    assert!(convs[0].messages.len() <= 2);
}

#[test]
fn non_array_documents_and_trailing_garbage_are_rejected() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = json_file(dir.path(), r#"{"conversations":[]}"#);
    assert!(matches!(
        read_export_with_limits(&path, &tight()),
        Err(ImportError::UnknownFormat)
    ));
    let path = json_file(dir.path(), "[] trailing");
    assert!(matches!(
        read_export_with_limits(&path, &tight()),
        Err(ImportError::Json(_))
    ));
}
