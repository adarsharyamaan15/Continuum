//! The token minimizer: keeps every prompt small without dropping what the
//! agent needs. Local and learned from the user's own runs; no model call.
//!
//! - [`Estimator`]: predicts a prompt's input tokens per agent with
//!   recursive least squares over a few text features, fitted to the input
//!   tokens each CLI reports when a run ends (it starts at ~4 characters per
//!   token and learns each agent's fixed overhead and rate).
//! - [`Utility`]: online logistic regression that learns which context
//!   pieces (memory notes, earlier steps' results) agents actually use,
//!   labelled after each run by whether the piece's distinctive words show
//!   up in what the agent wrote or the files it changed.
//! - [`select`]: picks pieces by expected usefulness per token within a
//!   token budget (a greedy knapsack), with a little exploration so pieces
//!   ranked low still get a chance to prove useful.
//! - [`compress`]: query-aware extractive compression for long text, plus
//!   lossless clean-ups (terminal colour codes, repeated lines, runs of
//!   blank lines, very long minified lines).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

// ------------------------------------------------------------- estimator

const EST_FEATURES: usize = 5;
/// How quickly old runs are forgotten (1.0 never forgets).
const FORGET: f64 = 0.98;

/// Text features for token estimation.
fn est_features(text: &str) -> [f64; EST_FEATURES] {
    let chars = text.chars().count() as f64;
    let non_ascii = text.chars().filter(|c| !c.is_ascii()).count() as f64;
    let symbols = text.chars().filter(|c| c.is_ascii_punctuation()).count() as f64;
    let lines = text.lines().count() as f64;
    [
        1.0,
        chars / 1000.0,
        non_ascii / 1000.0,
        symbols / 1000.0,
        lines / 100.0,
    ]
}

/// A recursive least squares fit of input tokens to prompt features.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Estimator {
    w: [f64; EST_FEATURES],
    p: [[f64; EST_FEATURES]; EST_FEATURES],
    pub samples: u64,
}

impl Default for Estimator {
    fn default() -> Self {
        // Prior: no overhead, 250 tokens per 1,000 characters, non-ASCII
        // and symbols a little dearer.
        let mut p = [[0.0; EST_FEATURES]; EST_FEATURES];
        for (i, row) in p.iter_mut().enumerate() {
            row[i] = 1_000.0;
        }
        Estimator {
            w: [0.0, 250.0, 300.0, 120.0, 0.0],
            p,
            samples: 0,
        }
    }
}

impl Estimator {
    /// Predicted input tokens for a prompt (never below 1 per 8 chars).
    pub fn estimate(&self, text: &str) -> f64 {
        let x = est_features(text);
        let y: f64 = self.w.iter().zip(x).map(|(w, x)| w * x).sum();
        let floor = text.chars().count() as f64 / 8.0;
        y.max(floor)
    }

    /// Tokens per character for text without the fixed overhead (for
    /// turning characters saved into tokens saved).
    pub fn per_char(&self) -> f64 {
        (self.w[1] / 1000.0).clamp(0.05, 1.0)
    }

    /// Learns from one run: the prompt and the input tokens the CLI
    /// reported for it.
    pub fn learn(&mut self, text: &str, input_tokens: f64) {
        if !input_tokens.is_finite() || input_tokens <= 0.0 {
            return;
        }
        let x = est_features(text);
        let mut px = [0.0; EST_FEATURES];
        for (i, row) in self.p.iter().enumerate() {
            px[i] = row.iter().zip(x).map(|(p, x)| p * x).sum();
        }
        let denom = FORGET + x.iter().zip(px).map(|(x, px)| x * px).sum::<f64>();
        if denom.abs() < 1e-9 {
            return;
        }
        let k: Vec<f64> = px.iter().map(|v| v / denom).collect();
        let err = input_tokens - self.w.iter().zip(x).map(|(w, x)| w * x).sum::<f64>();
        for (w, k) in self.w.iter_mut().zip(&k) {
            *w += k * err;
        }
        // P = (P - k (Px)ᵀ) / λ  (P is symmetric, so xᵀP = (Px)ᵀ)
        for i in 0..EST_FEATURES {
            for j in 0..EST_FEATURES {
                self.p[i][j] = (self.p[i][j] - k[i] * px[j]) / FORGET;
            }
        }
        self.samples += 1;
    }
}

// --------------------------------------------------------------- utility

/// What kind of context piece a chunk is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChunkKind {
    Preference,
    Decision,
    Fact,
    Lesson,
    Summary,
    Reference,
    StepResult,
}

impl ChunkKind {
    pub fn from_memory_kind(kind: &str) -> ChunkKind {
        match kind {
            "preference" => ChunkKind::Preference,
            "decision" => ChunkKind::Decision,
            "lesson" => ChunkKind::Lesson,
            "summary" => ChunkKind::Summary,
            "reference" => ChunkKind::Reference,
            _ => ChunkKind::Fact,
        }
    }
    fn index(self) -> usize {
        self as usize
    }
}

const KIND_COUNT: usize = 7;
const UTIL_FEATURES: usize = 7 + KIND_COUNT;

/// Facts about a context piece that predict whether an agent will use it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChunkFeatures {
    /// How well it matches the request (0–1).
    pub relevance: f64,
    /// Days since it was last changed.
    pub age_days: f64,
    pub pinned: bool,
    pub kind: ChunkKind,
    /// How often it was put in prompts / learned.
    pub uses: u32,
    pub seen: u32,
    /// Added by the user (not an agent).
    pub from_user: bool,
}

impl ChunkFeatures {
    fn vector(&self) -> [f64; UTIL_FEATURES] {
        let mut v = [0.0; UTIL_FEATURES];
        v[0] = 1.0;
        v[1] = self.relevance.clamp(0.0, 1.0);
        v[2] = (-self.age_days.max(0.0) / 30.0).exp();
        v[3] = f64::from(u8::from(self.pinned));
        v[4] = (f64::from(self.uses) + 1.0).ln() / 5.0;
        v[5] = (f64::from(self.seen) + 1.0).ln() / 3.0;
        v[6] = f64::from(u8::from(self.from_user));
        v[7 + self.kind.index()] = 1.0;
        v
    }
}

/// Online logistic regression: P(an agent uses this piece).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Utility {
    w: Vec<f64>,
    pub samples: u64,
    pub positives: u64,
}

impl Default for Utility {
    fn default() -> Self {
        // Priors: relevance matters most, then pinning; preferences and
        // decisions are worth more than old run summaries.
        let mut w = vec![0.0; UTIL_FEATURES];
        w[0] = -1.2;
        w[1] = 3.5;
        w[2] = 0.4;
        w[3] = 2.0;
        w[4] = 0.2;
        w[5] = 0.3;
        w[6] = 0.6;
        let kind = |k: ChunkKind| 7 + k.index();
        w[kind(ChunkKind::Preference)] = 0.8;
        w[kind(ChunkKind::Decision)] = 0.6;
        w[kind(ChunkKind::Lesson)] = 0.5;
        w[kind(ChunkKind::Fact)] = 0.2;
        w[kind(ChunkKind::Summary)] = -0.4;
        w[kind(ChunkKind::Reference)] = 0.0;
        w[kind(ChunkKind::StepResult)] = 0.7;
        Utility {
            w,
            samples: 0,
            positives: 0,
        }
    }
}

fn sigmoid(z: f64) -> f64 {
    1.0 / (1.0 + (-z).exp())
}

impl Utility {
    /// `_chars` is the piece's length (kept for future features).
    pub fn probability(&self, f: &ChunkFeatures, _chars: usize) -> f64 {
        let x = f.vector();
        sigmoid(self.w.iter().zip(x).map(|(w, x)| w * x).sum())
    }

    /// One gradient step on a labelled piece.
    pub fn learn(&mut self, f: &ChunkFeatures, chars: usize, used: bool) {
        const RATE: f64 = 0.15;
        const L2: f64 = 0.002;
        if self.w.len() != UTIL_FEATURES {
            *self = Utility::default();
        }
        let x = f.vector();
        let err = f64::from(u8::from(used)) - self.probability(f, chars);
        for (w, x) in self.w.iter_mut().zip(x) {
            *w += RATE * (err * x - L2 * *w);
        }
        self.samples += 1;
        self.positives += u64::from(used);
    }
}

// ------------------------------------------------------------- selection

/// A context piece offered to a prompt.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub id: String,
    pub text: String,
    pub features: ChunkFeatures,
}

/// Below this chance of being used, a piece is left out (unless pinned).
const KEEP_AT: f64 = 0.45;

/// What [`select`] chose.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Selection {
    /// Indexes into the candidates, best first.
    pub chosen: Vec<usize>,
    /// Estimated tokens of the chosen pieces.
    pub tokens: f64,
    /// Estimated tokens of the pieces left out.
    pub left_out_tokens: f64,
    /// The piece included only to learn about it, if any.
    pub explored: Option<usize>,
}

/// Picks pieces by usefulness per token within `budget` tokens: pinned
/// pieces first, then the best value. Once in roughly every eight prompts
/// (decided by `seed`, so runs are repeatable) one lower-ranked piece that
/// still fits is added so the model keeps learning about pieces it would
/// otherwise never see.
pub fn select(
    candidates: &[Candidate],
    utility: &Utility,
    tokens_of: impl Fn(&str) -> f64,
    budget: f64,
    seed: u64,
) -> Selection {
    let mut scored: Vec<(usize, f64, f64)> = candidates
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let t = tokens_of(&c.text).max(1.0);
            let p = utility.probability(&c.features, c.text.chars().count());
            (i, p, t)
        })
        .collect();
    // Pinned first, then expected usefulness per token (with a floor so a
    // short useless note never beats a strong long one).
    scored.sort_by(|a, b| {
        let pa = candidates[a.0].features.pinned;
        let pb = candidates[b.0].features.pinned;
        pb.cmp(&pa).then_with(|| {
            let va = a.1 / a.2.max(40.0);
            let vb = b.1 / b.2.max(40.0);
            vb.partial_cmp(&va).unwrap_or(std::cmp::Ordering::Equal)
        })
    });
    let mut sel = Selection::default();
    let mut skipped: Vec<(usize, f64)> = Vec::new();
    for (i, p, t) in scored {
        let keep = candidates[i].features.pinned || p >= KEEP_AT;
        if keep && sel.tokens + t <= budget {
            sel.chosen.push(i);
            sel.tokens += t;
        } else {
            skipped.push((i, t));
        }
    }
    if seed % 8 == 0 {
        if let Some(&(i, t)) = skipped
            .iter()
            .find(|(_, t)| sel.tokens + t <= budget * 1.15)
        {
            sel.chosen.push(i);
            sel.tokens += t;
            sel.explored = Some(i);
            skipped.retain(|(j, _)| *j != i);
        }
    }
    sel.left_out_tokens = skipped.iter().map(|(_, t)| t).sum();
    sel
}

// ------------------------------------------------------------- labelling

const STOP: &[&str] = &[
    "this", "that", "with", "from", "have", "will", "your", "into", "when", "then", "than",
    "there", "their", "they", "them", "what", "which", "should", "would", "could", "about",
    "using", "used", "uses", "make", "made", "only", "also", "each", "every", "some", "more",
    "most", "just", "like", "file", "files", "code", "user", "users", "keep", "need", "here",
    "were", "been", "being", "does", "done", "were", "after", "before", "where", "while",
];

/// Words of four or more letters that aren't common words.
pub fn distinctive(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-' || c == '.'))
        .map(|w| {
            w.trim_matches(|c: char| c == '.' || c == '-')
                .to_lowercase()
        })
        .filter(|w| w.chars().count() >= 4 && !STOP.contains(&w.as_str()))
        .collect()
}

/// Whether an agent used a piece: enough of the piece's distinctive words
/// (those not already in the request) show up in its output.
pub fn was_used(piece: &str, request: &str, output: &str) -> bool {
    let asked = distinctive(request);
    let terms: BTreeSet<String> = distinctive(piece).difference(&asked).cloned().collect();
    if terms.is_empty() {
        return false;
    }
    let out = distinctive(output);
    let shared = terms.intersection(&out).count();
    shared >= 3 || (shared as f64 / terms.len() as f64) >= 0.25
}

/// How well a piece matches a request: shared distinctive words weighted by
/// rarity among the candidates (a small BM25-like score), scaled to 0–1.
pub fn relevance(request: &str, pieces: &[&str]) -> Vec<f64> {
    let q = distinctive(request);
    let docs: Vec<BTreeSet<String>> = pieces.iter().map(|p| distinctive(p)).collect();
    let n = docs.len().max(1) as f64;
    let mut df: HashMap<&str, f64> = HashMap::new();
    for d in &docs {
        for w in d {
            *df.entry(w.as_str()).or_default() += 1.0;
        }
    }
    let raw: Vec<f64> = docs
        .iter()
        .map(|d| {
            q.iter()
                .filter(|w| d.contains(*w))
                .map(|w| ((n + 1.0) / (df.get(w.as_str()).copied().unwrap_or(0.0) + 0.5)).ln())
                .sum::<f64>()
        })
        .collect();
    let max = raw.iter().copied().fold(0.0, f64::max);
    raw.iter()
        .map(|r| if max > 0.0 { r / max } else { 0.0 })
        .collect()
}

// ------------------------------------------------------------ compression

/// Removes terminal colour codes.
fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' && chars.peek() == Some(&'[') {
            chars.next();
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Lossless-enough clean-ups: colour codes, trailing spaces, runs of blank
/// lines, repeated lines (kept once with a count) and very long lines
/// (minified code, base64) cut in the middle.
pub fn tidy(text: &str) -> String {
    const LONG: usize = 600;
    let text = strip_ansi(text);
    let mut out: Vec<String> = Vec::new();
    let mut blank = 0;
    let mut last: Option<String> = None;
    let mut repeats = 0;
    let flush = |out: &mut Vec<String>, repeats: &mut usize| {
        if *repeats > 0 {
            if let Some(l) = out.last_mut() {
                l.push_str(&format!("  (×{})", *repeats + 1));
            }
            *repeats = 0;
        }
    };
    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        if !line.is_empty() && last.as_deref() == Some(line) {
            repeats += 1;
            continue;
        }
        flush(&mut out, &mut repeats);
        let kept = if line.chars().count() > LONG {
            let head: String = line.chars().take(LONG / 2).collect();
            let tail: String = line
                .chars()
                .rev()
                .take(80)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            format!(
                "{head} … [{} chars cut] … {tail}",
                line.chars().count() - LONG / 2 - 80
            )
        } else {
            line.to_owned()
        };
        last = Some(line.to_owned());
        out.push(kept);
    }
    flush(&mut out, &mut repeats);
    out.join("\n")
}

/// What [`compress`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compressed {
    pub text: String,
    pub before: usize,
    pub after: usize,
}

/// Shortens `text` to about `max_chars` keeping what matters for `query`:
/// blocks (paragraphs, list items, whole code blocks) are scored by the
/// query's words weighted by rarity, with a bonus for headings, errors and
/// the opening and closing blocks, and kept in their original order;
/// gaps are marked.
pub fn compress(text: &str, query: &str, max_chars: usize) -> Compressed {
    let before = text.chars().count();
    let tidied = tidy(text);
    if tidied.chars().count() <= max_chars {
        let after = tidied.chars().count();
        return Compressed {
            text: tidied,
            before,
            after,
        };
    }
    // Blocks: fenced code stays whole; otherwise blank-line separated.
    let mut blocks: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut in_code = false;
    for line in tidied.lines() {
        let fence = line.trim_start().starts_with("```");
        if fence {
            in_code = !in_code;
        }
        let breaks = !in_code && !fence && line.trim().is_empty();
        if breaks {
            if !current.trim().is_empty() {
                blocks.push(std::mem::take(&mut current));
            }
            current.clear();
        } else {
            if !current.is_empty() {
                current.push('\n');
            }
            current.push_str(line);
            if fence && !in_code {
                blocks.push(std::mem::take(&mut current));
            }
        }
    }
    if !current.trim().is_empty() {
        blocks.push(current);
    }
    let refs: Vec<&str> = blocks.iter().map(String::as_str).collect();
    let rel = relevance(query, &refs);
    let last = blocks.len().saturating_sub(1);
    let scores: Vec<f64> = blocks
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let lower = b.to_lowercase();
            let mut s = rel[i];
            if b.trim_start().starts_with('#') {
                s += 0.35;
            }
            if ["error", "failed", "panic", "exception", "warning", "todo"]
                .iter()
                .any(|w| lower.contains(w))
            {
                s += 0.3;
            }
            if i == 0 || i == last {
                s += 0.25;
            }
            // Context around a match (the code after "the bug is…").
            let before = if i > 0 { rel[i - 1] } else { 0.0 };
            let after = rel.get(i + 1).copied().unwrap_or(0.0);
            s += 0.4 * before.max(after);
            // Shorter blocks are cheaper for the same score.
            s / (1.0 + (b.chars().count() as f64 / 1500.0))
        })
        .collect();
    let mut order: Vec<usize> = (0..blocks.len()).collect();
    order.sort_by(|a, b| {
        scores[*b]
            .partial_cmp(&scores[*a])
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut keep = vec![false; blocks.len()];
    let mut used = 0;
    for i in order {
        let len = blocks[i].chars().count() + 2;
        if used + len <= max_chars {
            keep[i] = true;
            used += len;
        }
    }
    let mut out: Vec<String> = Vec::new();
    let mut gap = 0;
    for (i, b) in blocks.iter().enumerate() {
        if keep[i] {
            if gap > 0 {
                out.push(format!("[… {gap} part(s) left out …]"));
                gap = 0;
            }
            out.push(b.clone());
        } else {
            gap += 1;
        }
    }
    if gap > 0 {
        out.push(format!("[… {gap} part(s) left out …]"));
    }
    let text = out.join("\n\n");
    let after = text.chars().count();
    Compressed {
        text,
        before,
        after,
    }
}

// ----------------------------------------------------------------- model

/// Everything the minimizer has learned, stored as one JSON setting.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TokenModel {
    #[serde(default)]
    pub estimators: BTreeMap<String, Estimator>,
    #[serde(default)]
    pub utility: Utility,
    #[serde(default)]
    pub stats: Stats,
}

/// What the minimizer did, for the user to see.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stats {
    pub prompts: u64,
    /// Characters offered (memory and context) and characters sent.
    pub chars_offered: u64,
    pub chars_sent: u64,
    /// Estimated tokens not sent.
    pub tokens_saved: u64,
}

impl TokenModel {
    pub fn estimator(&self, agent: &str) -> Estimator {
        self.estimators.get(agent).cloned().unwrap_or_default()
    }

    /// Records a prompt's savings.
    pub fn record(&mut self, agent: &str, offered: usize, sent: usize) {
        let saved = offered.saturating_sub(sent) as f64 * self.estimator(agent).per_char();
        self.stats.prompts += 1;
        self.stats.chars_offered += offered as u64;
        self.stats.chars_sent += sent as u64;
        self.stats.tokens_saved += saved.round() as u64;
    }
}

/// Token budgets for context by effort: light runs get less context.
pub fn context_budget(effort: Option<&str>) -> f64 {
    match effort {
        Some("minimal") | Some("low") => 220.0,
        Some("high") => 650.0,
        Some("xhigh") | Some("max") => 900.0,
        _ => 420.0,
    }
}

/// Character budget for earlier steps' results in a team step's prompt.
pub fn step_budget(effort: Option<&str>) -> usize {
    match effort {
        Some("minimal") | Some("low") => 2_500,
        Some("high") => 7_000,
        Some("xhigh") | Some("max") => 10_000,
        _ => 4_500,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_estimator_learns_an_agents_overhead_and_rate() {
        let mut e = Estimator::default();
        let text = |n: usize| "word ".repeat(n / 5);
        // A CLI that adds 9,000 tokens of its own and counts ~3.5 chars/token.
        for i in 0..60 {
            let t = text(400 + i * 97 % 5000);
            let truth = 9_000.0 + t.chars().count() as f64 / 3.5;
            e.learn(&t, truth);
        }
        let probe = text(3000);
        let truth = 9_000.0 + probe.chars().count() as f64 / 3.5;
        let guess = e.estimate(&probe);
        assert!((guess - truth).abs() / truth < 0.05, "{guess} vs {truth}");
        assert_eq!(e.samples, 60);
        e.learn("x", f64::NAN);
        assert_eq!(e.samples, 60, "bad readings are ignored");
    }

    #[test]
    fn utility_learns_which_pieces_get_used() {
        let mut u = Utility::default();
        let f = |relevance: f64, kind: ChunkKind| ChunkFeatures {
            relevance,
            age_days: 1.0,
            pinned: false,
            kind,
            uses: 0,
            seen: 1,
            from_user: false,
        };
        // Old summaries are never used here; relevant lessons always are.
        let before = u.probability(&f(0.6, ChunkKind::Summary), 300);
        for _ in 0..200 {
            u.learn(&f(0.6, ChunkKind::Summary), 300, false);
            u.learn(&f(0.6, ChunkKind::Lesson), 300, true);
        }
        let after = u.probability(&f(0.6, ChunkKind::Summary), 300);
        assert!(after < before);
        assert!(u.probability(&f(0.6, ChunkKind::Lesson), 300) > 0.8);
        assert_eq!(u.samples, 400);
    }

    #[test]
    fn selection_respects_the_budget_and_pins() {
        let u = Utility::default();
        let c = |id: &str, text: &str, relevance: f64, pinned: bool| Candidate {
            id: id.into(),
            text: text.into(),
            features: ChunkFeatures {
                relevance,
                age_days: 0.0,
                pinned,
                kind: ChunkKind::Fact,
                uses: 0,
                seen: 1,
                from_user: false,
            },
        };
        let cands = vec![
            c("long", &"relevant detail ".repeat(200), 1.0, false),
            c("pin", "Always answer in British English", 0.0, true),
            c("good", "The menu data lives in data/menu.json", 0.9, false),
            c("weak", "Something unrelated about invoices", 0.0, false),
        ];
        let tokens = |t: &str| t.chars().count() as f64 / 4.0;
        let s = select(&cands, &u, tokens, 120.0, 1);
        let ids: Vec<&str> = s.chosen.iter().map(|i| cands[*i].id.as_str()).collect();
        assert_eq!(ids[0], "pin");
        assert!(ids.contains(&"good"));
        assert!(!ids.contains(&"long"), "over budget");
        assert!(!ids.contains(&"weak"), "not worth it");
        assert!(s.tokens <= 120.0 && s.left_out_tokens > 0.0);
        // Exploration adds one more piece that fits, now and then.
        let s = select(&cands, &u, tokens, 120.0, 8);
        assert!(s.explored.is_some());
    }

    #[test]
    fn usage_is_judged_by_distinctive_words_beyond_the_request() {
        let note = "Three.js is loaded from vendor/three.module.js, not a CDN";
        assert!(was_used(
            note,
            "add a 3d cup",
            "Imported three.module.js from vendor/ as before"
        ));
        assert!(!was_used(
            note,
            "add a 3d cup",
            "Made the hero heading larger"
        ));
        assert!(!was_used("make the page", "make the page", "make the page"));
        let r = relevance(
            "coffee menu prices",
            &[
                "Menu prices live in data/menu.json",
                "Deploy with fly",
                "coffee",
            ],
        );
        assert!(r[0] > r[1] && r[1] == 0.0);
    }

    #[test]
    fn tidy_cleans_without_losing_meaning() {
        let text = "\u{1b}[31mERROR\u{1b}[0m failed\n\n\n\nretrying\nretrying\nretrying\n";
        let t = tidy(text);
        assert_eq!(t, "ERROR failed\n\nretrying  (×3)");
        let long = format!("x{}", "a".repeat(5000));
        assert!(tidy(&long).len() < 1200);
    }

    #[test]
    fn compression_keeps_what_the_request_needs() {
        let mut text = String::from("# Report\n\nIntro paragraph.\n\n");
        for i in 0..40 {
            text.push_str(&format!(
                "Filler section {i} about unrelated weather and gardens.\n\n"
            ));
        }
        text.push_str("The checkout bug: payment intents are created twice when the button is double clicked.\n\n");
        text.push_str("```js\nbutton.disabled = true;\n\nawait pay();\n```\n\n");
        for i in 0..40 {
            text.push_str(&format!("More filler {i} on holidays.\n\n"));
        }
        text.push_str("Closing notes.");
        let c = compress(&text, "fix the checkout payment bug", 600);
        assert!(c.after <= 700, "{}", c.after);
        assert!(c.text.contains("payment intents are created twice"));
        assert!(
            c.text
                .contains("```js\nbutton.disabled = true;\n\nawait pay();\n```"),
            "code stays whole"
        );
        assert!(c.text.contains("left out"));
        assert!(c.before > c.after);
        let short = compress("short text", "x", 100);
        assert_eq!(short.text, "short text");
    }

    #[test]
    fn the_model_round_trips_and_counts_savings() {
        let mut m = TokenModel::default();
        m.record("codex", 4000, 1000);
        assert_eq!(m.stats.prompts, 1);
        assert_eq!(m.stats.tokens_saved, 750);
        let json = serde_json::to_string(&m).unwrap();
        let back: TokenModel = serde_json::from_str(&json).unwrap();
        assert_eq!(back, m);
        let empty: TokenModel = serde_json::from_str("{}").unwrap();
        assert_eq!(empty, TokenModel::default());
    }
}
