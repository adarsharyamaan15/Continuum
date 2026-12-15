//! The command center's orchestrator: the step between the user and the
//! agent screens.
//!
//! Every request passes through it before an agent sees it. It decides:
//! - whether the screen the user picked fits the request, and suggests a
//!   handoff when another screen's role fits clearly better or the picked
//!   screen's agent can't take work right now;
//! - when a request is several kinds of work and should go to the team;
//! - who coordinates a team, and which screen takes each planned step
//!   (moving steps off agents that can't run, off roles that don't fit, and
//!   onto idle screens so independent steps really run side by side).
//!
//! It is local and deterministic: it reads role names, summaries, skills and
//! a keyword lexicon. It never calls a model, so routing costs no plan usage
//! and sends nothing anywhere. The team plan itself is still written by the
//! coordinator agent; this only checks and balances who does what.

use crate::role::{builtin_roles, Role, RoleCategory};
use serde::Serialize;
use std::collections::{BTreeSet, HashMap, HashSet};

/// One agent screen, as the orchestrator sees it.
#[derive(Clone, Debug)]
pub struct Candidate<'a> {
    pub seat_id: &'a str,
    pub label: &'a str,
    pub agent: &'a str,
    pub role: Option<&'a Role>,
    /// Why this screen's agent can't take work right now, if it can't.
    pub unavailable: Option<&'a str>,
}

impl Candidate<'_> {
    fn available(&self) -> bool {
        self.unavailable.is_none()
    }

    /// "Codex 2 · Researcher", or just the label for a general screen.
    pub fn title(&self) -> String {
        match self.role {
            Some(r) => format!("{} · {}", self.label, r.name),
            None => self.label.to_owned(),
        }
    }
}

/// How well a request matches a role, and the words that matched.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Fit {
    pub score: u32,
    pub matched: Vec<String>,
}

/// What the orchestrator does with a request sent to one screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "suggest", rename_all = "snake_case")]
pub enum Route {
    /// Run it where the user sent it.
    Proceed,
    /// Suggest handing it to another screen.
    Seat { to: String, reason: String },
    /// Suggest giving it to the whole team.
    Team { reason: String },
}

/// How strong the evidence must be before the orchestrator overrides the
/// coordinator's choice of screen for a step (at least two matching terms,
/// or one multi-word term plus one more): one incidental word like "facts"
/// must not move a build step to the researcher.
const OVERRIDE_PLAN_SCORE: u32 = 4;

/// Where one planned team step goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Assignment {
    pub key: String,
    pub seat: String,
    /// The screen the coordinator planned it for, when it was moved.
    pub moved_from: Option<String>,
    pub reason: Option<String>,
}

/// A step of the coordinator's plan, as the orchestrator checks it.
#[derive(Clone, Debug)]
pub struct PlannedStep<'a> {
    pub key: &'a str,
    /// Title and instructions: what the step is about.
    pub text: String,
    pub seat: &'a str,
    pub depends_on: &'a [String],
}

/// Words that point at each built-in role. Matching is on whole words
/// (with simple plural and -ing/-ed forms), case-insensitive.
fn lexicon(role_id: &str) -> &'static [&'static str] {
    match role_id {
        "builtin:frontend-developer" => &[
            "website",
            "web site",
            "webpage",
            "web page",
            "landing page",
            "homepage",
            "frontend",
            "front end",
            "html",
            "css",
            "javascript",
            "typescript",
            "react",
            "vue",
            "svelte",
            "component",
            "responsive",
            "three js",
            "threejs",
            "webgl",
            "3d",
            "animation",
            "browser",
            "hero section",
            "navbar",
            "tailwind",
        ],
        "builtin:backend-developer" => &[
            "api",
            "backend",
            "back end",
            "server",
            "endpoint",
            "auth",
            "authentication",
            "service",
            "microservice",
            "webhook",
            "rest",
            "graphql",
            "express",
            "django",
            "flask",
            "rails",
            "business logic",
        ],
        "builtin:full-stack-developer" => &[
            "full stack",
            "fullstack",
            "end to end",
            "web app",
            "feature",
            "signup",
            "login",
            "app",
            "website",
            "web page",
            "landing page",
            "html",
            "css",
            "javascript",
            "frontend",
            "backend",
            "api",
            "server",
            "database",
            "implement",
        ],
        "builtin:mobile-developer" => &[
            "ios",
            "android",
            "mobile",
            "iphone",
            "ipad",
            "swift",
            "swiftui",
            "kotlin",
            "react native",
            "flutter",
            "app store",
        ],
        "builtin:refactorer" => &[
            "refactor",
            "restructure",
            "clean up the code",
            "simplify the code",
            "technical debt",
            "tech debt",
            "duplication",
        ],
        "builtin:api-designer" => &[
            "api design",
            "contract",
            "openapi",
            "swagger",
            "endpoints",
            "versioning",
            "request and response",
        ],
        "builtin:devops-engineer" => &[
            "deploy",
            "deployment",
            "ci",
            "ci cd",
            "pipeline",
            "docker",
            "kubernetes",
            "github actions",
            "hosting",
            "infrastructure",
            "terraform",
            "release",
            "build script",
        ],
        "builtin:sre" => &[
            "monitoring",
            "alert",
            "incident",
            "outage",
            "uptime",
            "reliability",
            "on call",
            "logs",
            "latency",
            "resilience",
        ],
        "builtin:database-engineer" => &[
            "sql",
            "database",
            "schema",
            "migration",
            "query",
            "postgres",
            "mysql",
            "sqlite",
            "database index",
            "table design",
        ],
        "builtin:performance-engineer" => &[
            "performance",
            "slow",
            "speed up",
            "faster",
            "optimize",
            "optimise",
            "memory",
            "profiling",
            "benchmark",
            "bottleneck",
            "load time",
        ],
        "builtin:file-organizer" => &[
            "organize",
            "organise",
            "sort",
            "rename",
            "tidy",
            "folder",
            "declutter",
            "downloads",
            "clean up my",
            "file names",
            "move files",
        ],
        "builtin:code-reviewer" => &[
            "review",
            "code review",
            "pull request",
            "diff",
            "look over",
            "second opinion",
        ],
        "builtin:qa-engineer" => &[
            "test",
            "testing",
            "test plan",
            "unit test",
            "qa",
            "coverage",
            "e2e",
            "test cases",
        ],
        "builtin:security-reviewer" => &[
            "security",
            "vulnerability",
            "vulnerabilities",
            "secure",
            "xss",
            "injection",
            "secrets",
            "pentest",
            "csrf",
        ],
        "builtin:error-corrector" => &[
            "error",
            "bug",
            "crash",
            "fix",
            "broken",
            "failing",
            "exception",
            "stack trace",
            "debug",
            "not working",
            "doesn't work",
        ],
        "builtin:accessibility-auditor" => &[
            "accessibility",
            "accessible",
            "a11y",
            "wcag",
            "screen reader",
            "contrast",
            "keyboard navigation",
        ],
        "builtin:fact-checker" => &[
            "fact check",
            "fact checking",
            "verify the claims",
            "check the facts",
            "accuracy",
            "citation",
            "is it true",
        ],
        "builtin:researcher" => &[
            "research",
            "find out",
            "investigate",
            "look up",
            "learn about",
            "sources",
            "background",
            "facts",
            "history",
            "overview",
            "information about",
            "study",
        ],
        "builtin:competitive-analyst" => &[
            "competitor",
            "competition",
            "market",
            "alternatives",
            "compare products",
            "pricing",
            "versus",
        ],
        "builtin:prompt-engineer" => &[
            "prompt",
            "system prompt",
            "llm",
            "gpt",
            "instructions for the agent",
        ],
        "builtin:product-planner" => &[
            "roadmap",
            "scope",
            "requirements",
            "spec",
            "mvp",
            "user stories",
            "product plan",
            "feature list",
        ],
        "builtin:project-coordinator" => &[
            "coordinate",
            "split the work",
            "divide the work",
            "assign",
            "milestones",
            "project plan",
            "break down",
            "share tasks",
        ],
        "builtin:technical-writer" => &[
            "documentation",
            "docs",
            "readme",
            "guide",
            "how to",
            "tutorial",
            "manual",
            "api docs",
        ],
        "builtin:summarizer" => &[
            "summarize",
            "summarise",
            "summary",
            "tldr",
            "tl dr",
            "key points",
            "recap",
            "digest",
            "condense",
        ],
        "builtin:copy-editor" => &[
            "proofread",
            "grammar",
            "spelling",
            "tone",
            "rewrite",
            "polish the text",
            "typos",
            "copy edit",
            "edit the text",
        ],
        "builtin:translator" => &[
            "translate",
            "translation",
            "french",
            "spanish",
            "german",
            "urdu",
            "hindi",
            "japanese",
            "chinese",
            "arabic",
            "italian",
            "portuguese",
        ],
        "builtin:ux-writer" => &[
            "microcopy",
            "button text",
            "error messages",
            "onboarding copy",
            "ui text",
            "copywriting",
            "tagline",
            "headline",
            "slogan",
            "website copy",
        ],
        "builtin:data-analyst" => &[
            "data",
            "analyze",
            "analyse",
            "analysis",
            "statistics",
            "numbers",
            "trend",
            "chart",
            "metrics",
            "average",
            "dataset",
            "insights",
        ],
        "builtin:spreadsheet-builder" => &[
            "spreadsheet",
            "csv",
            "excel",
            "sheet",
            "budget",
            "tracker",
            "columns",
            "table",
        ],
        "builtin:ui-designer" => &[
            "design",
            "layout",
            "mockup",
            "wireframe",
            "ui",
            "ux",
            "visual",
            "colors",
            "colour",
            "typography",
            "branding",
            "logo",
            "3d",
            "3d assets",
            "illustration",
            "icons",
            "theme",
            "look and feel",
            "figma",
            "style guide",
            "assets",
            "graphics",
        ],
        "builtin:game-developer" => &[
            "game",
            "games",
            "gameplay",
            "video game",
            "level design",
            "sprite",
            "phaser",
            "pygame",
            "godot",
            "bevy",
            "unity",
            "player",
            "enemy",
            "high score",
            "platformer",
            "multiplayer",
        ],
        "builtin:desktop-developer" => &[
            "desktop app",
            "electron",
            "tauri",
            "mac app",
            "macos app",
            "windows app",
            "menu bar",
            "system tray",
            "native app",
            "swiftui",
            "wails",
        ],
        "builtin:extension-developer" => &[
            "extension",
            "chrome extension",
            "browser extension",
            "plugin",
            "vs code extension",
            "vscode extension",
            "add on",
            "manifest v3",
        ],
        "builtin:bot-developer" => &[
            "bot",
            "chatbot",
            "discord",
            "discord bot",
            "slack bot",
            "telegram",
            "telegram bot",
            "slash command",
        ],
        "builtin:automation-engineer" => &[
            "automate",
            "automation",
            "cron",
            "scheduled",
            "batch rename",
            "shell script",
            "scrape",
            "scraper",
            "workflow automation",
            "rename files",
        ],
        "builtin:cloud-architect" => &[
            "aws",
            "azure",
            "gcp",
            "google cloud",
            "cloud",
            "serverless",
            "lambda",
            "kubernetes",
            "terraform",
            "infrastructure",
            "cloud architecture",
        ],
        "builtin:release-manager" => &[
            "release",
            "version bump",
            "semver",
            "release notes",
            "changelog",
            "publish a release",
            "ship a version",
        ],
        "builtin:it-helper" => &[
            "mac",
            "macbook",
            "my computer",
            "laptop",
            "disk space",
            "printer",
            "wifi",
            "slow computer",
            "troubleshoot",
            "install an app",
            "icloud",
            "backup my",
        ],
        "builtin:ux-reviewer" => &[
            "usability",
            "user flow",
            "onboarding",
            "friction",
            "ux review",
            "heuristic",
            "confusing",
            "user experience",
            "checkout flow",
        ],
        "builtin:policy-summarizer" => &[
            "contract",
            "terms of service",
            "terms and conditions",
            "privacy policy",
            "clause",
            "agreement",
            "nda",
            "lease",
            "compliance",
            "gdpr",
        ],
        "builtin:bug-hunter" => &[
            "bug",
            "bugs",
            "broken",
            "crash",
            "crashes",
            "not working",
            "regression",
            "reproduce",
            "stack trace",
        ],
        "builtin:seo-specialist" => &[
            "seo",
            "search engine",
            "meta description",
            "keywords",
            "ranking",
            "sitemap",
            "schema markup",
            "organic traffic",
            "google search",
        ],
        "builtin:market-researcher" => &[
            "market",
            "market size",
            "audience",
            "target customers",
            "customer segment",
            "survey",
            "demand",
            "trend",
            "trends",
            "tam",
        ],
        "builtin:ux-researcher" => &[
            "user research",
            "interview",
            "interviews",
            "usability test",
            "persona",
            "personas",
            "journey map",
            "user feedback",
            "survey questions",
        ],
        "builtin:academic-researcher" => &[
            "paper",
            "papers",
            "literature review",
            "study",
            "studies",
            "journal",
            "arxiv",
            "thesis",
            "peer reviewed",
            "citation",
            "citations",
        ],
        "builtin:product-manager" => &[
            "roadmap",
            "prd",
            "requirements",
            "user story",
            "user stories",
            "feature spec",
            "prioritize",
            "mvp",
            "backlog",
            "acceptance criteria",
        ],
        "builtin:business-strategist" => &[
            "business plan",
            "pricing",
            "go to market",
            "revenue",
            "strategy",
            "swot",
            "investor",
            "fundraising",
            "unit economics",
            "business model",
        ],
        "builtin:marketing-copywriter" => &[
            "ad",
            "ads",
            "tagline",
            "slogan",
            "headline",
            "campaign",
            "marketing copy",
            "product description",
            "call to action",
            "sales page",
        ],
        "builtin:social-media-writer" => &[
            "tweet",
            "tweets",
            "twitter thread",
            "linkedin post",
            "instagram",
            "caption",
            "captions",
            "social media",
            "hashtag",
            "tiktok",
        ],
        "builtin:email-writer" => &[
            "email",
            "emails",
            "newsletter",
            "reply",
            "follow up",
            "outreach",
            "cold email",
            "inbox",
        ],
        "builtin:blog-writer" => &[
            "blog",
            "blog post",
            "article",
            "articles",
            "essay",
            "long form",
            "op ed",
        ],
        "builtin:resume-writer" => &[
            "resume",
            "cv",
            "cover letter",
            "job application",
            "linkedin profile",
            "portfolio bio",
        ],
        "builtin:presentation-writer" => &[
            "slides",
            "presentation",
            "deck",
            "keynote",
            "powerpoint",
            "speaker notes",
            "pitch deck",
        ],
        "builtin:scriptwriter" => &[
            "video script",
            "youtube",
            "podcast",
            "storyboard",
            "voiceover",
            "shorts",
            "reel",
            "screenplay",
        ],
        "builtin:tutor" => &[
            "teach",
            "teach me",
            "lesson",
            "lessons",
            "quiz",
            "homework",
            "study guide",
            "flashcards",
            "tutorial",
            "explain like",
        ],
        "builtin:ml-engineer" => &[
            "machine learning",
            "model training",
            "train a model",
            "neural network",
            "pytorch",
            "tensorflow",
            "embedding",
            "fine tune",
            "classifier",
            "inference",
        ],
        "builtin:data-engineer" => &[
            "pipeline",
            "etl",
            "ingest",
            "data warehouse",
            "airflow",
            "dbt",
            "parquet",
            "data pipeline",
            "batch job",
        ],
        "builtin:finance-analyst" => &[
            "budget",
            "expenses",
            "invoice",
            "invoices",
            "forecast",
            "cash flow",
            "profit",
            "financial model",
            "accounting",
            "tax",
        ],
        "builtin:dashboard-designer" => &[
            "dashboard",
            "dashboards",
            "kpi",
            "visualization",
            "data viz",
            "graph",
            "graphs",
        ],
        "builtin:brand-designer" => &[
            "brand",
            "branding",
            "logo",
            "palette",
            "color scheme",
            "style guide",
            "visual identity",
            "typography",
        ],
        "builtin:3d-artist" => &[
            "3d model",
            "3d models",
            "blender",
            "gltf",
            "glb",
            "low poly",
            "mesh",
            "texture",
            "3d asset",
            "3d assets",
        ],
        "builtin:motion-designer" => &[
            "motion",
            "transition",
            "transitions",
            "micro interaction",
            "lottie",
            "keyframe",
            "motion design",
        ],
        "builtin:image-prompt-designer" => &[
            "image prompt",
            "illustration",
            "illustrations",
            "midjourney",
            "image generation",
            "artwork",
            "poster",
            "thumbnail",
        ],
        _ => &[],
    }
}

/// Words that say "use the whole team".
const TEAM_WORDS: &[&str] = &[
    "team",
    "coordinate",
    "collaborate",
    "work together",
    "all agents",
    "all the agents",
    "every agent",
    "each agent",
    "split the work",
    "divide the work",
    "share tasks",
    "share the tasks",
    "in parallel",
];

/// Words too common to mean anything when taken from a custom role's text.
const STOP_WORDS: &[&str] = &[
    "about",
    "after",
    "agent",
    "agents",
    "also",
    "always",
    "and",
    "any",
    "best",
    "clear",
    "developer",
    "engineer",
    "every",
    "from",
    "help",
    "helps",
    "into",
    "make",
    "makes",
    "more",
    "most",
    "only",
    "other",
    "role",
    "should",
    "specialist",
    "than",
    "that",
    "their",
    "them",
    "then",
    "they",
    "this",
    "what",
    "when",
    "with",
    "work",
    "works",
    "your",
];

/// Lower-cased words separated by single spaces, padded with a space at
/// each end so whole-word matches are plain substring checks.
fn normalize(text: &str) -> String {
    let words: Vec<String> = text
        .to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '+' || c == '#'))
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect();
    format!(" {} ", words.join(" "))
}

/// The forms a term may take: plurals, -ing, -ed.
fn forms(term: &str) -> Vec<String> {
    let mut out = vec![term.to_owned()];
    let (head, last) = match term.rsplit_once(' ') {
        Some((h, l)) => (format!("{h} "), l.to_owned()),
        None => (String::new(), term.to_owned()),
    };
    if last.len() < 3 || last.chars().any(|c| c.is_ascii_digit()) {
        return out;
    }
    let mut endings = vec![
        format!("{last}s"),
        format!("{last}es"),
        format!("{last}ed"),
        format!("{last}ing"),
    ];
    if let Some(stem) = last.strip_suffix('e') {
        endings.push(format!("{stem}ing"));
        endings.push(format!("{last}d"));
    }
    if let Some(stem) = last.strip_suffix('y') {
        endings.push(format!("{stem}ies"));
    }
    out.extend(endings.into_iter().map(|e| format!("{head}{e}")));
    out
}

fn contains_term(text: &str, term: &str) -> bool {
    let term = normalize(term);
    let term = term.trim();
    !term.is_empty() && forms(term).iter().any(|f| text.contains(&format!(" {f} ")))
}

/// The words that point at a role: the curated lexicon for a built-in role
/// (its name and summary are too loose: "Fact checker" would claim every
/// mention of "facts"), and for a custom role the meaningful words of its
/// name and summary. Skill names count for both.
fn role_terms(role: &Role) -> Vec<String> {
    let mut terms: Vec<String> = lexicon(&role.id).iter().map(|t| (*t).to_owned()).collect();
    // Built-in roles match only their curated words: their names,
    // summaries and default skills ("write-tests") would match unrelated
    // requests. Custom roles have no lexicon, so their own words count.
    let mut own = String::new();
    if terms.is_empty() {
        own = format!("{} {}", role.name, role.summary);
        for skill in &role.skills {
            own.push(' ');
            own.push_str(&skill.name);
        }
    }
    for word in normalize(&own).split_whitespace() {
        if word.len() >= 4 && !STOP_WORDS.contains(&word) && !terms.iter().any(|t| t == word) {
            terms.push(word.to_owned());
        }
    }
    terms
}

/// How well `request` fits `role`. A screen with no role fits nothing in
/// particular (and everything in general).
pub fn fit(request: &str, role: Option<&Role>) -> Fit {
    let Some(role) = role else {
        return Fit::default();
    };
    let text = normalize(request);
    let mut fit = Fit::default();
    let mut seen = HashSet::new();
    for term in role_terms(role) {
        if contains_term(&text, &term) && seen.insert(term.clone()) {
            fit.score += if term.contains(' ') { 3 } else { 2 };
            fit.matched.push(term);
        }
    }
    fit
}

/// The kinds of work a request mentions, judged against the whole role
/// library (not just the seated roles).
pub fn kinds_of_work(request: &str) -> BTreeSet<&'static str> {
    builtin_roles()
        .iter()
        .filter(|r| r.category != RoleCategory::Plan && fit(request, Some(r)).score >= 2)
        .map(|r| r.category.label())
        .collect()
}

/// How many separate pieces of work a request lists ("research X, design Y
/// and build Z" is three).
fn parts(request: &str) -> usize {
    let mut text = format!(" {} ", request.to_lowercase());
    for joiner in [" and then ", " then ", " and ", ". ", "; ", ", ", "\n"] {
        text = text.replace(joiner, "|");
    }
    text.split('|')
        .filter(|p| p.split_whitespace().count() >= 2)
        .count()
}

fn asks_for_team(request: &str) -> bool {
    let text = normalize(request);
    TEAM_WORDS.iter().any(|w| contains_term(&text, w))
}

/// The best available screen for some work, by role fit; ties go to the
/// screen whose role suits its agent, then to the earlier screen.
fn best_seat<'a, 'b>(
    text: &str,
    seats: &'b [Candidate<'a>],
    except: Option<&str>,
) -> Option<(&'b Candidate<'a>, Fit)> {
    let mut best: Option<(&Candidate, Fit, bool)> = None;
    for seat in seats
        .iter()
        .filter(|s| s.available() && Some(s.seat_id) != except)
    {
        let f = fit(text, seat.role);
        let suits = seat
            .role
            .map(|r| r.suggested_agent == seat.agent || r.suggested_agent == "any")
            .unwrap_or(false);
        let better = match &best {
            None => true,
            Some((_, bf, bs)) => f.score > bf.score || (f.score == bf.score && suits && !bs),
        };
        if better {
            best = Some((seat, f, suits));
        }
    }
    best.map(|(s, f, _)| (s, f))
}

fn matched_words(f: &Fit) -> String {
    let words: Vec<&str> = f.matched.iter().take(3).map(String::as_str).collect();
    if words.is_empty() {
        String::new()
    } else {
        format!(" (it mentions {})", words.join(", "))
    }
}

/// Decides what happens to a request the user sent to `chosen`.
pub fn route(request: &str, chosen: &str, seats: &[Candidate]) -> Route {
    let Some(me) = seats.iter().find(|s| s.seat_id == chosen) else {
        return Route::Proceed;
    };
    let available = seats.iter().filter(|s| s.available()).count();
    // Several kinds of work, or the user asked for teamwork: the team.
    if available >= 2 {
        let kinds = kinds_of_work(request);
        if asks_for_team(request) {
            return Route::Team {
                reason: "You asked for teamwork: a coordinator can split this across the screens and pass results between them.".into(),
            };
        }
        if kinds.len() >= 3 && parts(request) >= 3 {
            let list: Vec<&str> = kinds.iter().copied().collect();
            return Route::Team {
                reason: format!(
                    "This is several kinds of work ({}). The team can split it and run the parts at the same time.",
                    list.join(", ").to_lowercase()
                ),
            };
        }
    }
    // The chosen screen's agent can't run now: the best one that can.
    if let Some(why) = me.unavailable {
        return match best_seat(request, seats, Some(me.seat_id)) {
            Some((to, f)) => Route::Seat {
                to: to.seat_id.into(),
                reason: format!(
                    "{} can't take work right now: {why} {} can{}.",
                    me.label,
                    to.title(),
                    matched_words(&f)
                ),
            },
            None => Route::Proceed,
        };
    }
    // Another screen's role fits clearly better.
    let mine = fit(request, me.role);
    if let Some((to, f)) = best_seat(request, seats, Some(me.seat_id)) {
        let mismatch = me.role.is_some() && mine.score == 0 && f.score >= 2;
        let clearly_better = f.score >= mine.score + 4;
        if mismatch || clearly_better {
            return Route::Seat {
                to: to.seat_id.into(),
                reason: format!(
                    "This looks like work for {}{}{}.",
                    to.title(),
                    matched_words(&f),
                    match me.role {
                        Some(r) if mine.score == 0 =>
                            format!(", not for a {}", r.name.to_lowercase()),
                        _ => String::new(),
                    }
                ),
            };
        }
    }
    Route::Proceed
}

/// Who plans a team run: a project coordinator if one is seated and can
/// run, then a product planner, then the screen the user picked, then any
/// screen that can run.
pub fn coordinator<'a, 'b>(
    seats: &'b [Candidate<'a>],
    preferred: &str,
) -> Option<&'b Candidate<'a>> {
    let has_role = |id: &str| {
        seats
            .iter()
            .find(|s| s.available() && s.role.map(|r| r.id == id).unwrap_or(false))
    };
    has_role("builtin:project-coordinator")
        .or_else(|| has_role("builtin:product-planner"))
        .or_else(|| {
            seats
                .iter()
                .find(|s| s.available() && s.seat_id == preferred)
        })
        .or_else(|| seats.iter().find(|s| s.available()))
}

/// Every step's prerequisites, direct and indirect.
fn ancestry(steps: &[PlannedStep]) -> HashMap<String, HashSet<String>> {
    let direct: HashMap<&str, &[String]> = steps.iter().map(|s| (s.key, s.depends_on)).collect();
    let mut out = HashMap::new();
    for step in steps {
        let mut seen: HashSet<String> = HashSet::new();
        let mut todo: Vec<String> = step.depends_on.to_vec();
        while let Some(k) = todo.pop() {
            if seen.insert(k.clone()) {
                if let Some(more) = direct.get(k.as_str()) {
                    todo.extend(more.iter().cloned());
                }
            }
        }
        out.insert(step.key.to_owned(), seen);
    }
    out
}

/// Checks the coordinator's plan and decides who does each step, in plan
/// order. A step is moved when its screen's agent can't run, when its
/// screen's role has nothing to do with it and another's does, or when its
/// screen already has a step running at the same time and an equally
/// fitting screen is free. Everything else stays where the coordinator put
/// it.
pub fn assign(steps: &[PlannedStep], seats: &[Candidate]) -> Vec<Assignment> {
    let ancestors = ancestry(steps);
    let parallel = |a: &str, b: &str| {
        a != b
            && !ancestors.get(a).map(|s| s.contains(b)).unwrap_or(false)
            && !ancestors.get(b).map(|s| s.contains(a)).unwrap_or(false)
    };
    let mut taken: HashMap<String, Vec<String>> = HashMap::new();
    let mut out = Vec::new();
    for step in steps {
        let busy_with = |seat: &str, taken: &HashMap<String, Vec<String>>| -> Option<String> {
            taken
                .get(seat)
                .and_then(|keys| keys.iter().find(|k| parallel(step.key, k)).cloned())
        };
        let planned = seats.iter().find(|s| s.seat_id == step.seat);
        let mut choice = step.seat.to_owned();
        let mut reason = None;
        match planned {
            Some(p) if p.available() => {
                let pf = fit(&step.text, p.role);
                let other = best_seat(&step.text, seats, Some(p.seat_id));
                if let Some((b, bf)) = other.filter(|(_, bf)| {
                    p.role.is_some() && pf.score == 0 && bf.score >= OVERRIDE_PLAN_SCORE
                }) {
                    choice = b.seat_id.to_owned();
                    reason = Some(format!(
                        "fits {} better than {}{}",
                        b.title(),
                        p.title(),
                        matched_words(&bf)
                    ));
                } else if let Some(clash) = busy_with(p.seat_id, &taken) {
                    // Spread work that runs at the same time across free screens.
                    let free = seats
                        .iter()
                        .filter(|s| s.available() && s.seat_id != p.seat_id)
                        .filter(|s| busy_with(s.seat_id, &taken).is_none())
                        .map(|s| (s, fit(&step.text, s.role).score))
                        .filter(|(_, score)| *score >= pf.score)
                        .max_by_key(|(s, score)| {
                            (
                                *score,
                                std::cmp::Reverse(taken.get(s.seat_id).map(Vec::len).unwrap_or(0)),
                            )
                        });
                    if let Some((s, _)) = free {
                        choice = s.seat_id.to_owned();
                        reason = Some(format!(
                            "{} is already doing `{clash}` at the same time; {} was free",
                            p.label, s.label
                        ));
                    }
                }
            }
            _ => {
                let why = planned
                    .and_then(|p| {
                        p.unavailable
                            .map(|w| format!("{} can't take work right now: {w}", p.label))
                    })
                    .unwrap_or_else(|| "its screen was removed".into());
                let target = seats
                    .iter()
                    .filter(|s| s.available())
                    .map(|s| (s, fit(&step.text, s.role).score))
                    .max_by_key(|(s, score)| {
                        (
                            *score,
                            busy_with(s.seat_id, &taken).is_none(),
                            std::cmp::Reverse(taken.get(s.seat_id).map(Vec::len).unwrap_or(0)),
                        )
                    });
                if let Some((s, _)) = target {
                    choice = s.seat_id.to_owned();
                    reason = Some(why);
                }
            }
        }
        taken
            .entry(choice.clone())
            .or_default()
            .push(step.key.to_owned());
        out.push(Assignment {
            key: step.key.to_owned(),
            moved_from: (choice != step.seat).then(|| step.seat.to_owned()),
            seat: choice,
            reason,
        });
    }
    out
}

/// Whether an agent's failure message means it hit a usage or rate limit
/// (so the work should move to another agent rather than just fail).
pub fn is_limit_failure(detail: &str) -> bool {
    let d = detail.to_lowercase();
    (d.contains("limit")
        && ["usage", "rate", "reached", "hit your", "exceeded", "quota"]
            .iter()
            .any(|w| d.contains(w)))
        || d.contains("quota exceeded")
        || d.contains("429")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn best_builtin(request: &str) -> String {
        let roles = builtin_roles();
        roles
            .iter()
            .max_by_key(|r| fit(request, Some(r)).score)
            .map(|r| r.id.clone())
            .unwrap_or_default()
    }

    #[test]
    fn new_roles_attract_their_own_work() {
        assert_eq!(
            best_builtin("Write SEO meta descriptions and a sitemap for the shop"),
            "builtin:seo-specialist"
        );
        assert_eq!(
            best_builtin("Draft a cold email and a follow up to the investor"),
            "builtin:email-writer"
        );
        assert_eq!(
            best_builtin("Make a Discord bot with a slash command for dice rolls"),
            "builtin:bot-developer"
        );
        assert_eq!(
            best_builtin("Summarize this lease and the NDA clause by clause"),
            "builtin:policy-summarizer"
        );
        assert_eq!(
            best_builtin("Build a platformer game with a high score table"),
            "builtin:game-developer"
        );
        assert_eq!(
            best_builtin("Make me flashcards and a quiz for my biology homework"),
            "builtin:tutor"
        );
    }

    #[test]
    fn default_skills_dont_change_what_built_in_roles_match() {
        // "write-tests" is a default skill of the QA role; "write" must not
        // pull writing requests towards it.
        let qa = builtin_roles()
            .into_iter()
            .find(|r| r.id == "builtin:qa-engineer")
            .unwrap();
        assert!(!qa.skills.is_empty());
        assert_eq!(
            fit("Write a short welcome message for new members", Some(&qa)).score,
            0
        );
    }
    use crate::role::builtin_role;

    fn role(id: &str) -> Role {
        builtin_role(&format!("builtin:{id}")).unwrap()
    }

    fn seat<'a>(id: &'a str, agent: &'a str, role: Option<&'a Role>) -> Candidate<'a> {
        Candidate {
            seat_id: id,
            label: id,
            agent,
            role,
            unavailable: None,
        }
    }

    #[test]
    fn words_match_whole_words_and_simple_forms() {
        let text = normalize("Organizing my Downloads; build a landing-page with CSS.");
        assert!(contains_term(&text, "organize"));
        assert!(contains_term(&text, "downloads"));
        assert!(contains_term(&text, "landing page"));
        assert!(contains_term(&text, "css"));
        assert!(!contains_term(&text, "page builder"));
        assert!(
            !contains_term(&normalize("capital"), "api"),
            "no matches inside words"
        );
    }

    #[test]
    fn a_request_for_another_role_suggests_that_screen() {
        let (org, front, research) = (
            role("file-organizer"),
            role("frontend-developer"),
            role("researcher"),
        );
        let seats = [
            seat("organizer", "codex", Some(&org)),
            seat("front", "claude-code", Some(&front)),
            seat("research", "codex", Some(&research)),
        ];
        match route(
            "Build a responsive landing page in HTML and CSS",
            "organizer",
            &seats,
        ) {
            Route::Seat { to, reason } => {
                assert_eq!(to, "front");
                assert!(reason.contains("Frontend developer"), "{reason}");
                assert!(reason.contains("not for a file organizer"), "{reason}");
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(
            route(
                "Rename and sort the files in my Downloads folder",
                "organizer",
                &seats
            ),
            Route::Proceed
        );
    }

    #[test]
    fn work_that_fits_the_chosen_role_stays_put() {
        let (design, front) = (role("ui-designer"), role("frontend-developer"));
        let seats = [
            seat("design", "claude-code", Some(&design)),
            seat("front", "claude-code", Some(&front)),
        ];
        assert_eq!(
            route(
                "Design the layout and colors of the coffee site",
                "design",
                &seats
            ),
            Route::Proceed
        );
    }

    #[test]
    fn a_screen_whose_agent_cant_run_hands_off_to_one_that_can() {
        let (front, front2) = (role("frontend-developer"), role("full-stack-developer"));
        let mut a = seat("claude", "claude-code", Some(&front));
        a.unavailable = Some("its 5-hour limit is used up.");
        let seats = [a, seat("codex", "codex", Some(&front2))];
        match route("Fix the navbar CSS", "claude", &seats) {
            Route::Seat { to, reason } => {
                assert_eq!(to, "codex");
                assert!(
                    reason.starts_with("claude can't take work right now: its 5-hour limit"),
                    "{reason}"
                );
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn several_kinds_of_work_or_asking_for_teamwork_suggests_the_team() {
        let (a, b) = (role("ui-designer"), role("researcher"));
        let seats = [seat("a", "codex", Some(&a)), seat("b", "codex", Some(&b))];
        assert!(matches!(
            route("make me an amazing website on coffee, 3d assets and everything, coordinate together and share tasks", "a", &seats),
            Route::Team { .. }
        ));
        assert!(matches!(
            route(
                "Research coffee history, design a logo, build the website and write the docs",
                "a",
                &seats
            ),
            Route::Team { .. }
        ));
        // One screen that can run can't make a team.
        let mut lonely = seats.clone();
        lonely[1].unavailable = Some("limit");
        assert!(!matches!(
            route("coordinate the team", "a", &lonely),
            Route::Team { .. }
        ));
    }

    #[test]
    fn one_piece_of_work_with_incidental_words_is_not_team_work() {
        let (org, front, research) = (
            role("file-organizer"),
            role("frontend-developer"),
            role("researcher"),
        );
        let seats = [
            seat("organizer", "codex", Some(&org)),
            seat("front", "codex", Some(&front)),
            seat("research", "codex", Some(&research)),
        ];
        // Caught live: "index", "facts" and "notes" must not make this look
        // like database, fact-checking and research work.
        let request = "Build index.html: a small responsive web page with inline CSS that lists the three coffee facts from notes.txt.";
        assert_eq!(parts(request), 1);
        match route(request, "organizer", &seats) {
            Route::Seat { to, .. } => assert_eq!(to, "front"),
            other => panic!("{other:?}"),
        }
        assert_eq!(
            parts("Research coffee history, design a logo, build the website and write the docs"),
            4
        );
    }

    #[test]
    fn custom_roles_match_on_their_own_name_summary_and_skills() {
        let mut barista = role("researcher");
        barista.id = "custom:1".into();
        barista.name = "Coffee expert".into();
        barista.summary = "Brewing methods and espresso recipes".into();
        let f = fit("Write espresso recipes for the menu", Some(&barista));
        assert!(f.matched.contains(&"espresso".to_owned()), "{f:?}");
        assert!(f.matched.contains(&"recipes".to_owned()), "{f:?}");
    }

    #[test]
    fn the_coordinator_is_a_coordinating_role_that_can_run() {
        let (coord, design) = (role("project-coordinator"), role("ui-designer"));
        let mut c = seat("coord", "codex", Some(&coord));
        let seats = [seat("design", "claude-code", Some(&design)), c.clone()];
        assert_eq!(coordinator(&seats, "design").unwrap().seat_id, "coord");
        c.unavailable = Some("limit");
        let seats = [seat("design", "claude-code", Some(&design)), c];
        assert_eq!(coordinator(&seats, "design").unwrap().seat_id, "design");
    }

    fn step<'a>(key: &'a str, text: &str, seat: &'a str, deps: &'a [String]) -> PlannedStep<'a> {
        PlannedStep {
            key,
            text: text.into(),
            seat,
            depends_on: deps,
        }
    }

    #[test]
    fn plan_steps_move_off_agents_that_cant_run_and_off_unrelated_roles() {
        let (front, research, org) = (
            role("frontend-developer"),
            role("researcher"),
            role("file-organizer"),
        );
        let mut claude = seat("claude", "claude-code", Some(&front));
        claude.unavailable = Some("its 5-hour limit is used up.");
        let seats = [
            claude,
            seat("research", "codex", Some(&research)),
            seat("org", "codex", Some(&org)),
        ];
        let none: Vec<String> = vec![];
        let after = vec!["facts".to_owned()];
        let steps = [
            step(
                "facts",
                "Research coffee history and origins",
                "research",
                &none,
            ),
            step(
                "page",
                "Build index.html and style.css for the site",
                "claude",
                &after,
            ),
            step("sort", "Build the hero section in HTML", "org", &after),
        ];
        let a = assign(&steps, &seats);
        assert_eq!(a[0].seat, "research");
        assert_eq!(a[0].moved_from, None);
        assert_ne!(a[1].seat, "claude", "Claude can't run");
        assert!(a[1]
            .reason
            .as_deref()
            .unwrap()
            .contains("can't take work right now"));
        assert_eq!(a[1].moved_from.as_deref(), Some("claude"));
        // The organizer has nothing to do with HTML; the researcher doesn't
        // either, so nobody fits better and the planner's choice stands —
        // unless the step runs alongside another on the same screen.
        assert!(a.iter().all(|x| x.seat != "claude"));
    }

    #[test]
    fn one_incidental_word_doesnt_override_the_coordinator() {
        // Caught live: a build step planned for the full-stack developer
        // was moved to the researcher because it mentioned "facts".
        let (full, research) = (role("full-stack-developer"), role("researcher"));
        let seats = [
            seat("full", "codex", Some(&full)),
            seat("research", "codex", Some(&research)),
        ];
        let none: Vec<String> = vec![];
        let steps = [step(
            "build",
            "Build the page\nCreate index.html with inline CSS using the facts, the tagline and the palette.",
            "full",
            &none,
        )];
        let a = assign(&steps, &seats);
        assert_eq!(a[0].seat, "full");
        assert_eq!(a[0].moved_from, None);
        // A step with nothing to do with the planned role and plenty to do
        // with another still moves.
        let org = role("file-organizer");
        let seats = [
            seat("org", "codex", Some(&org)),
            seat("research", "codex", Some(&research)),
        ];
        let steps = [step(
            "dig",
            "Research the history and background of espresso; find out sources",
            "org",
            &none,
        )];
        assert_eq!(assign(&steps, &seats)[0].seat, "research");
    }

    #[test]
    fn independent_steps_spread_across_free_screens() {
        let (w1, w2, w3) = (
            role("technical-writer"),
            role("technical-writer"),
            role("summarizer"),
        );
        let seats = [
            seat("a", "codex", Some(&w1)),
            seat("b", "codex", Some(&w2)),
            seat("c", "codex", Some(&w3)),
        ];
        let none: Vec<String> = vec![];
        let both = vec!["one".to_owned(), "two".to_owned()];
        let steps = [
            step("one", "Write the install guide", "a", &none),
            step("two", "Write the usage guide", "a", &none),
            step("join", "Write the index of both guides", "a", &both),
        ];
        let a = assign(&steps, &seats);
        assert_eq!(a[0].seat, "a");
        assert_eq!(
            a[1].seat, "b",
            "runs at the same time as `one`, so it moves to a free writer"
        );
        assert!(a[1].reason.as_deref().unwrap().contains("at the same time"));
        assert_eq!(
            a[2].seat, "a",
            "the combining step runs after both, so `a` is free again"
        );
    }

    #[test]
    fn limit_failures_are_recognized() {
        assert!(is_limit_failure("Claude AI usage limit reached|1797100000"));
        assert!(is_limit_failure(
            "You've hit your usage limit. Upgrade to Pro"
        ));
        assert!(is_limit_failure("Rate limit exceeded"));
        assert!(!is_limit_failure("The agent wrote nothing"));
    }
}
