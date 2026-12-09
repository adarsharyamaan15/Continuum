//! Context engine.
//!
//! - [`import`]: reads the official data exports of ChatGPT and Claude
//!   (`conversations.json`, or the `.zip` they come in) so a past
//!   conversation can become a Continuum project. Exports are created by the
//!   user from each app's settings; nothing is scraped from the apps.
//! - [`handoff`]: renders the message a user pastes into the Claude app for a
//!   guided (manual) handoff.
//! - [`trim`]: keeps long memory entries within a context budget.

pub mod handoff;
pub mod import;

/// Shortens `text` to about `max_chars`, keeping the beginning and the end
/// (where the most recent state of a conversation usually is).
pub fn trim(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_owned();
    }
    let head = max_chars / 3;
    let tail = max_chars - head;
    let start: String = text.chars().take(head).collect();
    let end: String = text.chars().skip(count - tail).collect();
    format!(
        "{start}\n\n[… {} characters omitted …]\n\n{end}",
        count - max_chars
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn trim_keeps_both_ends() {
        let text = "a".repeat(50) + &"b".repeat(50);
        let out = super::trim(&text, 30);
        assert!(out.starts_with("aaaaaaaaaa"));
        assert!(out.ends_with("bbbbbbbbbb"));
        assert!(out.contains("70 characters omitted"));
        assert_eq!(super::trim("short", 30), "short");
    }
}
