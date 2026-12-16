//! Project templates: the tech stacks a new project can start from
//! (ADR 0009).
//!
//! Each stack names the official command that sets it up, when there is a
//! non-interactive one, and a small built-in starter that Continuum writes
//! itself when that command's tool isn't installed or the command fails.
//! Commands are fixed here and never come from an agent or the user; only
//! the placeholders `{name}` (folder-safe slug), `{pkg}` (the slug with
//! underscores) and `{title}` (a cleaned display name) vary. Conventions
//! (install, dev, build and test commands) go into the project's
//! `AGENTS.md` so every agent works the same way, and drive the live
//! preview.

use serde::Serialize;

/// Groups shown in the stack picker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StackGroup {
    Start,
    Web,
    Backend,
    Mobile,
    Desktop,
    Cli,
    Games,
    Data,
    Extensions,
    Docs,
}

impl StackGroup {
    pub const ALL: [StackGroup; 10] = [
        StackGroup::Start,
        StackGroup::Web,
        StackGroup::Backend,
        StackGroup::Mobile,
        StackGroup::Desktop,
        StackGroup::Cli,
        StackGroup::Games,
        StackGroup::Data,
        StackGroup::Extensions,
        StackGroup::Docs,
    ];

    pub fn label(self) -> &'static str {
        match self {
            StackGroup::Start => "Start simple",
            StackGroup::Web => "Websites & web apps",
            StackGroup::Backend => "Backends & APIs",
            StackGroup::Mobile => "Mobile apps",
            StackGroup::Desktop => "Desktop apps",
            StackGroup::Cli => "Command-line tools & libraries",
            StackGroup::Games => "Games & 3D",
            StackGroup::Data => "Data & AI",
            StackGroup::Extensions => "Extensions & bots",
            StackGroup::Docs => "Docs & infrastructure",
        }
    }
}

/// An official setup command. It runs in the new, empty project folder,
/// or, when `creates_dir` is set, in a temporary folder where it creates
/// `{name}/`, whose contents Continuum then moves into the project.
#[derive(Clone, Copy, Debug)]
pub struct Scaffold {
    pub program: &'static str,
    pub args: &'static [&'static str],
    pub creates_dir: bool,
}

/// How the project is installed, run, built and tested.
#[derive(Clone, Copy, Debug)]
pub struct Conventions {
    pub install: Option<&'static str>,
    pub dev: Option<&'static str>,
    pub build: Option<&'static str>,
    pub test: Option<&'static str>,
    /// Where `dev` serves the app, when it's a server.
    pub port: Option<u16>,
}

pub const NO_CONVENTIONS: Conventions = Conventions {
    install: None,
    dev: None,
    build: None,
    test: None,
    port: None,
};

#[derive(Clone, Copy, Debug)]
pub struct Stack {
    pub id: &'static str,
    pub name: &'static str,
    pub group: StackGroup,
    pub summary: &'static str,
    /// Tools the official command needs on PATH (see [`tool_label`]).
    pub needs: &'static [&'static str],
    pub scaffold: Option<Scaffold>,
    /// Files written when there's no command, or it can't run.
    pub starter: &'static [(&'static str, &'static str)],
    pub conventions: Conventions,
    /// Guidance for agents, added to `AGENTS.md`.
    pub notes: &'static str,
    /// Skills installed by default for this stack.
    pub skills: &'static [&'static str],
}

/// What the stack picker shows.
#[derive(Clone, Debug, Serialize)]
pub struct StackInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub group: StackGroup,
    pub group_label: &'static str,
    pub summary: &'static str,
    pub needs: Vec<&'static str>,
    pub needs_labels: Vec<&'static str>,
    /// The setup command as it would run, for the picker's detail line.
    pub command: Option<String>,
    pub dev: Option<&'static str>,
    pub port: Option<u16>,
}

/// Values substituted into commands and starter files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vars {
    pub name: String,
    pub pkg: String,
    pub title: String,
}

impl Vars {
    /// `slug` must already be a safe folder name (lowercase letters,
    /// digits and dashes); `title` is cleaned here.
    pub fn new(title: &str, slug: &str) -> Self {
        let title: String = title
            .chars()
            .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '.' | ','))
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let mut pkg = slug.replace('-', "_");
        if pkg.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            pkg = format!("app_{pkg}");
        }
        Vars {
            name: slug.to_owned(),
            pkg,
            title: if title.is_empty() {
                "My project".into()
            } else {
                title
            },
        }
    }

    pub fn fill(&self, text: &str) -> String {
        text.replace("{name}", &self.name)
            .replace("{pkg}", &self.pkg)
            .replace("{title}", &self.title)
    }
}

impl Scaffold {
    /// The command line, as shown to the user (never run through a shell).
    pub fn command_line(&self, vars: &Vars) -> String {
        let mut parts = vec![self.program.to_owned()];
        parts.extend(self.args.iter().map(|a| vars.fill(a)));
        parts.join(" ")
    }
}

impl Stack {
    pub fn info(&self) -> StackInfo {
        let sample = Vars::new("My project", "my-project");
        StackInfo {
            id: self.id,
            name: self.name,
            group: self.group,
            group_label: self.group.label(),
            summary: self.summary,
            needs: self.needs.to_vec(),
            needs_labels: self.needs.iter().map(|t| tool_label(t)).collect(),
            command: self.scaffold.map(|s| s.command_line(&sample)),
            dev: self.conventions.dev,
            port: self.conventions.port,
        }
    }
}

/// Every stack, in picker order.
pub fn catalog() -> &'static [Stack] {
    STACKS
}

pub fn find(id: &str) -> Option<&'static Stack> {
    STACKS.iter().find(|s| s.id == id)
}

/// A friendly name for a tool on PATH.
pub fn tool_label(tool: &str) -> &'static str {
    match tool {
        "node" | "npm" | "npx" => "Node.js",
        "python3" => "Python 3",
        "cargo" => "Rust",
        "go" => "Go",
        "deno" => "Deno",
        "bun" => "Bun",
        "ruby" => "Ruby",
        "rails" => "Ruby on Rails",
        "jekyll" => "Jekyll",
        "php" => "PHP",
        "composer" => "Composer",
        "dotnet" => ".NET SDK",
        "java" => "Java",
        "flutter" => "Flutter",
        "hugo" => "Hugo",
        "mdbook" => "mdBook",
        "mix" => "Elixir",
        "wails" => "Wails",
        "swift" => "Swift (Xcode)",
        "xcodegen" => "XcodeGen",
        "godot" => "Godot",
        "terraform" => "Terraform",
        "docker" => "Docker",
        "django-admin" => "Django",
        _ => "a tool",
    }
}

/// The `AGENTS.md` written into a new project: what it is, how to work in
/// it, and the stack's conventions. Codex reads `AGENTS.md`; Claude Code
/// reads `CLAUDE.md`, which imports this file.
pub fn agents_md(title: &str, stack: Option<&Stack>, other_stack: Option<&str>) -> String {
    let mut out = format!("# {title}\n\nThis project was started in Continuum. ");
    match (stack, other_stack) {
        (Some(s), _) => out.push_str(&format!("Stack: **{}** ({}).\n", s.name, s.summary)),
        (None, Some(o)) if !o.trim().is_empty() => out.push_str(&format!(
            "Requested stack: **{}**. If the project isn't set up yet, set it up with that stack's official tooling first.\n",
            o.trim()
        )),
        _ => out.push_str("No stack was chosen; pick what fits the request.\n"),
    }
    if let Some(s) = stack {
        let c = s.conventions;
        let rows = [
            ("Install", c.install),
            ("Run (dev)", c.dev),
            ("Build", c.build),
            ("Test", c.test),
        ];
        if rows.iter().any(|(_, v)| v.is_some()) {
            out.push_str("\n## Commands\n\n");
            for (label, value) in rows {
                if let Some(v) = value {
                    out.push_str(&format!("- {label}: `{v}`\n"));
                }
            }
            if let Some(p) = c.port {
                out.push_str(&format!(
                    "- The dev server listens on http://localhost:{p}\n"
                ));
            }
        }
        if !s.notes.is_empty() {
            out.push_str(&format!("\n## Notes for this stack\n\n{}\n", s.notes));
        }
    }
    out.push_str(
        "\n## Working here\n\n\
         - Keep changes small and explain what you changed and why.\n\
         - Keep the project runnable: after a change, the dev command above should still work.\n\
         - Skills for this project are in `.agents/skills/` (and `.claude/skills/`); use the ones that fit the task.\n\
         - Files the user shared for this project are in `inputs/`.\n\
         - Never commit secrets; read configuration from environment variables and document them in the README.\n",
    );
    out
}

/// The `CLAUDE.md` written next to `AGENTS.md`.
pub const CLAUDE_MD: &str =
    "@AGENTS.md\n\nThis file imports AGENTS.md so Claude Code and Codex follow the same project notes.\n";

// ------------------------------------------------------------------ catalog

const fn cmd(program: &'static str, args: &'static [&'static str]) -> Option<Scaffold> {
    Some(Scaffold {
        program,
        args,
        creates_dir: false,
    })
}

const fn cmd_in_new_dir(program: &'static str, args: &'static [&'static str]) -> Option<Scaffold> {
    Some(Scaffold {
        program,
        args,
        creates_dir: true,
    })
}

const NODE: &[&str] = &["node"];
const PY: &[&str] = &["python3"];
const RUST: &[&str] = &["cargo"];
const GO: &[&str] = &["go"];

const NPM: Conventions = Conventions {
    install: Some("npm install"),
    dev: Some("npm run dev"),
    build: Some("npm run build"),
    test: None,
    port: None,
};

const fn npm(port: u16) -> Conventions {
    Conventions {
        port: Some(port),
        ..NPM
    }
}

const PY_VENV: Option<&str> =
    Some("python3 -m venv .venv && . .venv/bin/activate && pip install -r requirements.txt");

const BASE: Stack = Stack {
    id: "",
    name: "",
    group: StackGroup::Start,
    summary: "",
    needs: &[],
    scaffold: None,
    starter: &[],
    conventions: NO_CONVENTIONS,
    notes: "",
    skills: &[],
};

// Shared starter files.
const README: (&str, &str) = (
    "README.md",
    "# {title}\n\nStarted in Continuum. See AGENTS.md for how to run it.\n",
);
const GITIGNORE_NODE: (&str, &str) = (".gitignore", "node_modules/\ndist/\n.env\n.DS_Store\n");
const GITIGNORE_PY: (&str, &str) = (".gitignore", ".venv/\n__pycache__/\n.env\n.DS_Store\n");
const GITIGNORE_RUST: (&str, &str) = (".gitignore", "target/\n.env\n.DS_Store\n");

const VITE_INDEX_JS: &str = "<!doctype html>\n<html lang=\"en\">\n  <head>\n    <meta charset=\"UTF-8\" />\n    <meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\" />\n    <title>{title}</title>\n  </head>\n  <body>\n    <div id=\"app\"></div>\n    <script type=\"module\" src=\"/src/main.js\"></script>\n  </body>\n</html>\n";

// Every entry starts from `..BASE` so the list reads uniformly, even where
// an entry happens to set every field.
#[allow(clippy::needless_update)]
static STACKS: &[Stack] = &[
    // ------------------------------------------------------------- start
    Stack {
        id: "blank",
        name: "Blank project",
        group: StackGroup::Start,
        summary: "An empty folder; the agents pick what fits",
        starter: &[README],
        ..BASE
    },
    Stack {
        id: "static-site",
        name: "HTML, CSS & JavaScript",
        group: StackGroup::Start,
        summary: "A plain website with no build step",
        starter: &[
            README,
            ("index.html", "<!doctype html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\">\n  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n  <title>{title}</title>\n  <link rel=\"stylesheet\" href=\"styles.css\">\n</head>\n<body>\n  <main>\n    <h1>{title}</h1>\n    <p>Edit index.html to get started.</p>\n  </main>\n  <script src=\"script.js\"></script>\n</body>\n</html>\n"),
            ("styles.css", ":root { color-scheme: light dark; font-family: system-ui, sans-serif; }\nbody { margin: 0; }\nmain { max-width: 60rem; margin: 0 auto; padding: 4rem 1.5rem; }\n"),
            ("script.js", "console.log(\"{title} is running\");\n"),
        ],
        notes: "No build step: open index.html, or use Continuum's PREVIEW. Keep it dependency-free unless the user asks otherwise.",
        skills: &["frontend-design", "responsive-check", "accessibility-audit", "seo", "design-references", "award-winning-web", "motion-design-principles", "web-vitals-optimization", "visual-qa-loop", "frontend-art-direction"],
        ..BASE
    },
    Stack {
        id: "notes-docs",
        name: "Documents & notes",
        group: StackGroup::Start,
        summary: "Markdown documents: reports, plans, research",
        starter: &[README, ("docs/index.md", "# {title}\n\n")],
        notes: "Write in Markdown under docs/. Cite sources with links when stating facts.",
        skills: &["research-with-citations", "summarize-docs", "copywriting"],
        ..BASE
    },
    // --------------------------------------------------------------- web
    Stack {
        id: "nextjs",
        name: "Next.js",
        group: StackGroup::Web,
        summary: "React framework with routing, server rendering and APIs",
        needs: NODE,
        scaffold: cmd("npx", &["--yes", "create-next-app@latest", ".", "--ts", "--eslint", "--tailwind", "--app", "--src-dir", "--import-alias", "@/*", "--use-npm", "--yes"]),
        starter: &[
            README,
            GITIGNORE_NODE,
            ("package.json", "{\n  \"name\": \"{name}\",\n  \"private\": true,\n  \"scripts\": { \"dev\": \"next dev\", \"build\": \"next build\", \"start\": \"next start\" },\n  \"dependencies\": { \"next\": \"latest\", \"react\": \"latest\", \"react-dom\": \"latest\" }\n}\n"),
            ("app/layout.jsx", "export const metadata = { title: \"{title}\" };\n\nexport default function RootLayout({ children }) {\n  return (\n    <html lang=\"en\">\n      <body>{children}</body>\n    </html>\n  );\n}\n"),
            ("app/page.jsx", "export default function Home() {\n  return <main><h1>{title}</h1></main>;\n}\n"),
        ],
        conventions: npm(3000),
        notes: "App Router under src/app (or app/). Use server components by default and client components only for interactivity.",
        skills: &["frontend-design", "seo", "accessibility-audit", "performance", "nextjs-app-router", "design-references", "motion-react-animations", "web-vitals-optimization", "visual-qa-loop", "frontend-art-direction"],
        ..BASE
    },
    Stack {
        id: "react-vite",
        name: "React + Vite",
        group: StackGroup::Web,
        summary: "A fast React single-page app",
        needs: NODE,
        scaffold: cmd("npx", &["--yes", "create-vite@latest", ".", "--template", "react-ts"]),
        starter: &[
            README,
            GITIGNORE_NODE,
            ("package.json", "{\n  \"name\": \"{name}\",\n  \"private\": true,\n  \"type\": \"module\",\n  \"scripts\": { \"dev\": \"vite\", \"build\": \"vite build\", \"preview\": \"vite preview\" },\n  \"dependencies\": { \"react\": \"latest\", \"react-dom\": \"latest\" },\n  \"devDependencies\": { \"vite\": \"latest\", \"@vitejs/plugin-react\": \"latest\" }\n}\n"),
            ("vite.config.js", "import { defineConfig } from \"vite\";\nimport react from \"@vitejs/plugin-react\";\n\nexport default defineConfig({ plugins: [react()] });\n"),
            ("index.html", "<!doctype html>\n<html lang=\"en\">\n  <head>\n    <meta charset=\"UTF-8\" />\n    <meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\" />\n    <title>{title}</title>\n  </head>\n  <body>\n    <div id=\"root\"></div>\n    <script type=\"module\" src=\"/src/main.jsx\"></script>\n  </body>\n</html>\n"),
            ("src/main.jsx", "import { createRoot } from \"react-dom/client\";\n\nfunction App() {\n  return <h1>{title}</h1>;\n}\n\ncreateRoot(document.getElementById(\"root\")).render(<App />);\n"),
        ],
        conventions: npm(5173),
        skills: &["frontend-design", "responsive-check", "accessibility-audit", "write-tests", "design-references", "award-winning-web", "motion-design-principles", "web-vitals-optimization", "visual-qa-loop", "frontend-art-direction"],
        ..BASE
    },
    Stack {
        id: "vue-vite",
        name: "Vue",
        group: StackGroup::Web,
        summary: "Vue 3 single-page app with Vite",
        needs: NODE,
        scaffold: cmd("npx", &["--yes", "create-vite@latest", ".", "--template", "vue-ts"]),
        starter: &[
            README,
            GITIGNORE_NODE,
            ("package.json", "{\n  \"name\": \"{name}\",\n  \"private\": true,\n  \"type\": \"module\",\n  \"scripts\": { \"dev\": \"vite\", \"build\": \"vite build\" },\n  \"dependencies\": { \"vue\": \"latest\" },\n  \"devDependencies\": { \"vite\": \"latest\", \"@vitejs/plugin-vue\": \"latest\" }\n}\n"),
            ("vite.config.js", "import { defineConfig } from \"vite\";\nimport vue from \"@vitejs/plugin-vue\";\n\nexport default defineConfig({ plugins: [vue()] });\n"),
            ("index.html", VITE_INDEX_JS),
            ("src/main.js", "import { createApp } from \"vue\";\nimport App from \"./App.vue\";\n\ncreateApp(App).mount(\"#app\");\n"),
            ("src/App.vue", "<template>\n  <h1>{title}</h1>\n</template>\n"),
        ],
        conventions: npm(5173),
        skills: &["frontend-design", "responsive-check", "accessibility-audit", "design-references", "award-winning-web", "motion-design-principles", "web-vitals-optimization", "visual-qa-loop", "frontend-art-direction"],
        ..BASE
    },
    Stack {
        id: "nuxt",
        name: "Nuxt",
        group: StackGroup::Web,
        summary: "Vue framework with routing and server rendering",
        needs: NODE,
        scaffold: cmd("npx", &["--yes", "nuxi@latest", "init", ".", "--packageManager=npm", "--gitInit=false", "--force"]),
        starter: &[
            README,
            GITIGNORE_NODE,
            ("package.json", "{\n  \"name\": \"{name}\",\n  \"private\": true,\n  \"type\": \"module\",\n  \"scripts\": { \"dev\": \"nuxt dev\", \"build\": \"nuxt build\" },\n  \"dependencies\": { \"nuxt\": \"latest\" }\n}\n"),
            ("app.vue", "<template>\n  <h1>{title}</h1>\n</template>\n"),
        ],
        conventions: npm(3000),
        skills: &["frontend-design", "seo", "accessibility-audit", "design-references", "award-winning-web", "motion-design-principles", "web-vitals-optimization", "visual-qa-loop", "frontend-art-direction"],
        ..BASE
    },
    Stack {
        id: "sveltekit",
        name: "SvelteKit",
        group: StackGroup::Web,
        summary: "Svelte framework with routing and server rendering",
        needs: NODE,
        scaffold: cmd("npx", &["--yes", "sv@latest", "create", ".", "--template", "minimal", "--types", "ts", "--no-add-ons", "--install", "npm"]),
        starter: &[
            README,
            GITIGNORE_NODE,
            ("package.json", "{\n  \"name\": \"{name}\",\n  \"private\": true,\n  \"type\": \"module\",\n  \"scripts\": { \"dev\": \"vite dev\", \"build\": \"vite build\" },\n  \"devDependencies\": { \"@sveltejs/kit\": \"latest\", \"@sveltejs/adapter-auto\": \"latest\", \"@sveltejs/vite-plugin-svelte\": \"latest\", \"svelte\": \"latest\", \"vite\": \"latest\" }\n}\n"),
            ("svelte.config.js", "import adapter from \"@sveltejs/adapter-auto\";\n\nexport default { kit: { adapter: adapter() } };\n"),
            ("vite.config.js", "import { sveltekit } from \"@sveltejs/kit/vite\";\nimport { defineConfig } from \"vite\";\n\nexport default defineConfig({ plugins: [sveltekit()] });\n"),
            ("src/app.html", "<!doctype html>\n<html lang=\"en\">\n  <head>\n    <meta charset=\"utf-8\" />\n    <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\" />\n    %sveltekit.head%\n  </head>\n  <body>\n    <div>%sveltekit.body%</div>\n  </body>\n</html>\n"),
            ("src/routes/+page.svelte", "<h1>{title}</h1>\n"),
        ],
        conventions: npm(5173),
        skills: &["frontend-design", "seo", "accessibility-audit", "design-references", "award-winning-web", "motion-design-principles", "web-vitals-optimization", "visual-qa-loop", "frontend-art-direction"],
        ..BASE
    },
    Stack {
        id: "svelte-vite",
        name: "Svelte",
        group: StackGroup::Web,
        summary: "Svelte single-page app with Vite",
        needs: NODE,
        scaffold: cmd("npx", &["--yes", "create-vite@latest", ".", "--template", "svelte-ts"]),
        starter: &[README, GITIGNORE_NODE, ("package.json", "{\n  \"name\": \"{name}\",\n  \"private\": true,\n  \"type\": \"module\",\n  \"scripts\": { \"dev\": \"vite\", \"build\": \"vite build\" },\n  \"devDependencies\": { \"svelte\": \"latest\", \"vite\": \"latest\", \"@sveltejs/vite-plugin-svelte\": \"latest\" }\n}\n")],
        conventions: npm(5173),
        notes: "If only package.json exists, finish the Vite + Svelte setup (vite.config.js, index.html, src/main.js, src/App.svelte).",
        skills: &["frontend-design", "responsive-check", "design-references", "award-winning-web", "motion-design-principles", "web-vitals-optimization", "visual-qa-loop", "frontend-art-direction"],
        ..BASE
    },
    Stack {
        id: "astro",
        name: "Astro",
        group: StackGroup::Web,
        summary: "Content-focused sites: blogs, docs, landing pages",
        needs: NODE,
        scaffold: cmd("npx", &["--yes", "create-astro@latest", ".", "--template", "minimal", "--install", "--no-git", "--yes"]),
        starter: &[
            README,
            GITIGNORE_NODE,
            ("package.json", "{\n  \"name\": \"{name}\",\n  \"private\": true,\n  \"type\": \"module\",\n  \"scripts\": { \"dev\": \"astro dev\", \"build\": \"astro build\" },\n  \"dependencies\": { \"astro\": \"latest\" }\n}\n"),
            ("src/pages/index.astro", "---\nconst title = \"{title}\";\n---\n<html lang=\"en\">\n  <head><meta charset=\"utf-8\" /><title>{title}</title></head>\n  <body><h1>{title}</h1></body>\n</html>\n"),
        ],
        conventions: npm(4321),
        skills: &["frontend-design", "seo", "performance", "copywriting", "design-references", "award-winning-web", "motion-design-principles", "web-vitals-optimization", "visual-qa-loop", "frontend-art-direction"],
        ..BASE
    },
    Stack {
        id: "react-router",
        name: "React Router (Remix)",
        group: StackGroup::Web,
        summary: "Full-stack React with nested routes and loaders",
        needs: NODE,
        scaffold: cmd("npx", &["--yes", "create-react-router@latest", ".", "--yes", "--no-git-init", "--install"]),
        starter: &[README, GITIGNORE_NODE],
        conventions: npm(5173),
        notes: "If only the README exists, set the project up with `npx create-react-router@latest .` first.",
        skills: &["frontend-design", "api-design", "accessibility-audit", "design-references", "award-winning-web", "motion-design-principles", "web-vitals-optimization", "visual-qa-loop", "frontend-art-direction"],
        ..BASE
    },
    Stack {
        id: "angular",
        name: "Angular",
        group: StackGroup::Web,
        summary: "Google's full framework for large web apps",
        needs: NODE,
        scaffold: cmd("npx", &["--yes", "@angular/cli@latest", "new", "{name}", "--directory", ".", "--defaults", "--skip-git", "--routing", "--style=css"]),
        starter: &[README, GITIGNORE_NODE],
        conventions: Conventions {
            install: Some("npm install"),
            dev: Some("npm start"),
            build: Some("npm run build"),
            test: Some("npm test"),
            port: Some(4200),
        },
        notes: "If only the README exists, set the project up with the Angular CLI first (`npx @angular/cli new`).",
        skills: &["frontend-design", "write-tests", "accessibility-audit", "design-references", "award-winning-web", "motion-design-principles", "web-vitals-optimization", "visual-qa-loop", "frontend-art-direction"],
        ..BASE
    },
    Stack {
        id: "solid-vite",
        name: "SolidJS",
        group: StackGroup::Web,
        summary: "Fine-grained reactive UI with Vite",
        needs: NODE,
        scaffold: cmd("npx", &["--yes", "create-vite@latest", ".", "--template", "solid-ts"]),
        starter: &[README, GITIGNORE_NODE, ("package.json", "{\n  \"name\": \"{name}\",\n  \"private\": true,\n  \"type\": \"module\",\n  \"scripts\": { \"dev\": \"vite\", \"build\": \"vite build\" },\n  \"dependencies\": { \"solid-js\": \"latest\" },\n  \"devDependencies\": { \"vite\": \"latest\", \"vite-plugin-solid\": \"latest\" }\n}\n")],
        conventions: npm(5173),
        skills: &["frontend-design", "design-references", "award-winning-web", "motion-design-principles", "web-vitals-optimization", "visual-qa-loop", "frontend-art-direction"],
        ..BASE
    },
    Stack {
        id: "qwik-vite",
        name: "Qwik",
        group: StackGroup::Web,
        summary: "Resumable apps that load almost no JavaScript up front",
        needs: NODE,
        scaffold: cmd("npx", &["--yes", "create-vite@latest", ".", "--template", "qwik-ts"]),
        starter: &[README, GITIGNORE_NODE],
        conventions: npm(5173),
        notes: "If only the README exists, set the project up with `npm create vite@latest . -- --template qwik-ts` first.",
        skills: &["frontend-design", "performance", "design-references", "award-winning-web", "motion-design-principles", "web-vitals-optimization", "visual-qa-loop", "frontend-art-direction"],
        ..BASE
    },
    Stack {
        id: "preact-vite",
        name: "Preact",
        group: StackGroup::Web,
        summary: "A 3 kB React alternative with Vite",
        needs: NODE,
        scaffold: cmd("npx", &["--yes", "create-vite@latest", ".", "--template", "preact-ts"]),
        starter: &[README, GITIGNORE_NODE, ("package.json", "{\n  \"name\": \"{name}\",\n  \"private\": true,\n  \"type\": \"module\",\n  \"scripts\": { \"dev\": \"vite\", \"build\": \"vite build\" },\n  \"dependencies\": { \"preact\": \"latest\" },\n  \"devDependencies\": { \"vite\": \"latest\", \"@preact/preset-vite\": \"latest\" }\n}\n")],
        conventions: npm(5173),
        skills: &["frontend-design", "design-references", "award-winning-web", "motion-design-principles", "web-vitals-optimization", "visual-qa-loop", "frontend-art-direction"],
        ..BASE
    },
    Stack {
        id: "lit-vite",
        name: "Lit (web components)",
        group: StackGroup::Web,
        summary: "Standard web components with Lit",
        needs: NODE,
        scaffold: cmd("npx", &["--yes", "create-vite@latest", ".", "--template", "lit-ts"]),
        starter: &[README, GITIGNORE_NODE, ("package.json", "{\n  \"name\": \"{name}\",\n  \"private\": true,\n  \"type\": \"module\",\n  \"scripts\": { \"dev\": \"vite\", \"build\": \"vite build\" },\n  \"dependencies\": { \"lit\": \"latest\" },\n  \"devDependencies\": { \"vite\": \"latest\" }\n}\n")],
        conventions: npm(5173),
        skills: &["frontend-design", "accessibility-audit", "design-references", "award-winning-web", "motion-design-principles", "web-vitals-optimization", "visual-qa-loop", "frontend-art-direction"],
        ..BASE
    },
    Stack {
        id: "vanilla-vite",
        name: "TypeScript + Vite",
        group: StackGroup::Web,
        summary: "No framework, just TypeScript and a fast dev server",
        needs: NODE,
        scaffold: cmd("npx", &["--yes", "create-vite@latest", ".", "--template", "vanilla-ts"]),
        starter: &[
            README,
            GITIGNORE_NODE,
            ("package.json", "{\n  \"name\": \"{name}\",\n  \"private\": true,\n  \"type\": \"module\",\n  \"scripts\": { \"dev\": \"vite\", \"build\": \"vite build\" },\n  \"devDependencies\": { \"vite\": \"latest\" }\n}\n"),
            ("index.html", VITE_INDEX_JS),
            ("src/main.js", "document.querySelector(\"#app\").innerHTML = \"<h1>{title}</h1>\";\n"),
        ],
        conventions: npm(5173),
        skills: &["frontend-design", "responsive-check", "design-references", "award-winning-web", "motion-design-principles", "web-vitals-optimization", "visual-qa-loop", "frontend-art-direction"],
        ..BASE
    },
    Stack {
        id: "eleventy",
        name: "Eleventy",
        group: StackGroup::Web,
        summary: "A simple static site generator",
        needs: NODE,
        starter: &[
            README,
            GITIGNORE_NODE,
            ("package.json", "{\n  \"name\": \"{name}\",\n  \"private\": true,\n  \"scripts\": { \"dev\": \"eleventy --serve\", \"build\": \"eleventy\" },\n  \"devDependencies\": { \"@11ty/eleventy\": \"latest\" }\n}\n"),
            ("index.md", "# {title}\n\nWelcome.\n"),
        ],
        conventions: npm(8080),
        skills: &["frontend-design", "seo", "copywriting", "design-references", "award-winning-web", "motion-design-principles", "web-vitals-optimization", "visual-qa-loop", "frontend-art-direction"],
        ..BASE
    },
    Stack {
        id: "hugo",
        name: "Hugo",
        group: StackGroup::Web,
        summary: "A very fast static site generator (Go)",
        needs: &["hugo"],
        scaffold: cmd("hugo", &["new", "site", ".", "--force"]),
        starter: &[README, ("hugo.toml", "baseURL = \"http://localhost/\"\nlanguageCode = \"en-us\"\ntitle = \"{title}\"\n"), ("content/_index.md", "# {title}\n")],
        conventions: Conventions {
            install: None,
            dev: Some("hugo server"),
            build: Some("hugo"),
            test: None,
            port: Some(1313),
        },
        skills: &["seo", "copywriting", "design-references", "award-winning-web", "motion-design-principles", "web-vitals-optimization", "visual-qa-loop", "frontend-art-direction"],
        ..BASE
    },
    Stack {
        id: "jekyll",
        name: "Jekyll",
        group: StackGroup::Web,
        summary: "Static blogs and sites (Ruby), GitHub Pages friendly",
        needs: &["jekyll"],
        scaffold: cmd("jekyll", &["new", ".", "--force"]),
        starter: &[README, ("_config.yml", "title: \"{title}\"\n"), ("index.md", "---\nlayout: default\n---\n# {title}\n")],
        conventions: Conventions {
            install: Some("bundle install"),
            dev: Some("bundle exec jekyll serve"),
            build: Some("bundle exec jekyll build"),
            test: None,
            port: Some(4000),
        },
        skills: &["seo", "copywriting", "design-references", "award-winning-web", "motion-design-principles", "web-vitals-optimization", "visual-qa-loop", "frontend-art-direction"],
        ..BASE
    },
    Stack {
        id: "docusaurus",
        name: "Docusaurus",
        group: StackGroup::Web,
        summary: "Documentation websites with versioning and search",
        needs: NODE,
        scaffold: cmd_in_new_dir("npx", &["--yes", "create-docusaurus@latest", "{name}", "classic", "--javascript"]),
        starter: &[README, GITIGNORE_NODE],
        conventions: Conventions {
            install: Some("npm install"),
            dev: Some("npm start"),
            build: Some("npm run build"),
            test: None,
            port: Some(3000),
        },
        notes: "If only the README exists, set the site up with `npx create-docusaurus@latest` first.",
        skills: &["readme", "copywriting", "seo", "api-docs-writing", "tutorial-writing"],
        ..BASE
    },
    Stack {
        id: "vitepress",
        name: "VitePress",
        group: StackGroup::Web,
        summary: "Docs sites from Markdown, powered by Vite",
        needs: NODE,
        starter: &[
            README,
            GITIGNORE_NODE,
            ("package.json", "{\n  \"name\": \"{name}\",\n  \"private\": true,\n  \"scripts\": { \"dev\": \"vitepress dev docs\", \"build\": \"vitepress build docs\" },\n  \"devDependencies\": { \"vitepress\": \"latest\" }\n}\n"),
            ("docs/index.md", "# {title}\n\nWelcome to the docs.\n"),
        ],
        conventions: npm(5173),
        skills: &["readme", "copywriting", "api-docs-writing", "tutorial-writing"],
        ..BASE
    },
    Stack {
        id: "threejs-site",
        name: "Three.js website",
        group: StackGroup::Web,
        summary: "A website with interactive 3D (Three.js + Vite)",
        needs: NODE,
        starter: &[
            README,
            GITIGNORE_NODE,
            ("package.json", "{\n  \"name\": \"{name}\",\n  \"private\": true,\n  \"type\": \"module\",\n  \"scripts\": { \"dev\": \"vite\", \"build\": \"vite build\" },\n  \"dependencies\": { \"three\": \"latest\" },\n  \"devDependencies\": { \"vite\": \"latest\" }\n}\n"),
            ("index.html", VITE_INDEX_JS),
            ("src/main.js", "import * as THREE from \"three\";\n\nconst scene = new THREE.Scene();\nconst camera = new THREE.PerspectiveCamera(60, innerWidth / innerHeight, 0.1, 100);\ncamera.position.z = 3;\nconst renderer = new THREE.WebGLRenderer({ antialias: true });\nrenderer.setSize(innerWidth, innerHeight);\ndocument.querySelector(\"#app\").appendChild(renderer.domElement);\nconst cube = new THREE.Mesh(new THREE.BoxGeometry(), new THREE.MeshNormalMaterial());\nscene.add(cube);\naddEventListener(\"resize\", () => {\n  camera.aspect = innerWidth / innerHeight;\n  camera.updateProjectionMatrix();\n  renderer.setSize(innerWidth, innerHeight);\n});\nrenderer.setAnimationLoop(() => {\n  cube.rotation.x += 0.01;\n  cube.rotation.y += 0.01;\n  renderer.render(scene, camera);\n});\n"),
        ],
        conventions: npm(5173),
        notes: "Respect reduced motion, provide a still fallback when WebGL is unavailable, and keep models small.",
        skills: &["threejs-scene", "frontend-design", "performance", "react-three-fiber-scenes", "webgl-shader-effects", "gsap-scroll-animations", "award-winning-web", "animation-performance", "frontend-art-direction"],
        ..BASE
    },
    // ----------------------------------------------------------- backend
    Stack {
        id: "express",
        name: "Express",
        group: StackGroup::Backend,
        summary: "The classic minimal Node.js web server",
        needs: NODE,
        starter: &[
            README,
            GITIGNORE_NODE,
            ("package.json", "{\n  \"name\": \"{name}\",\n  \"private\": true,\n  \"type\": \"module\",\n  \"scripts\": { \"dev\": \"node --watch index.js\", \"start\": \"node index.js\" },\n  \"dependencies\": { \"express\": \"latest\" }\n}\n"),
            ("index.js", "import express from \"express\";\n\nconst app = express();\napp.use(express.json());\napp.get(\"/\", (_req, res) => res.json({ name: \"{title}\", ok: true }));\n\nconst port = process.env.PORT ?? 3000;\napp.listen(port, () => console.log(`Listening on http://localhost:${port}`));\n"),
        ],
        conventions: npm(3000),
        skills: &["api-design", "error-handling", "security-review", "write-tests", "observability-setup", "rate-limiting-and-abuse", "secrets-management", "bugs-first-code-review"],
        ..BASE
    },
    Stack {
        id: "fastify",
        name: "Fastify",
        group: StackGroup::Backend,
        summary: "A fast, schema-first Node.js server",
        needs: NODE,
        starter: &[
            README,
            GITIGNORE_NODE,
            ("package.json", "{\n  \"name\": \"{name}\",\n  \"private\": true,\n  \"type\": \"module\",\n  \"scripts\": { \"dev\": \"node --watch server.js\", \"start\": \"node server.js\" },\n  \"dependencies\": { \"fastify\": \"latest\" }\n}\n"),
            ("server.js", "import Fastify from \"fastify\";\n\nconst app = Fastify({ logger: true });\napp.get(\"/\", async () => ({ name: \"{title}\", ok: true }));\napp.listen({ port: Number(process.env.PORT ?? 3000) });\n"),
        ],
        conventions: npm(3000),
        skills: &["api-design", "error-handling", "logging", "write-tests", "observability-setup", "rate-limiting-and-abuse", "secrets-management", "bugs-first-code-review"],
        ..BASE
    },
    Stack {
        id: "nestjs",
        name: "NestJS",
        group: StackGroup::Backend,
        summary: "Structured TypeScript backends with modules and DI",
        needs: NODE,
        scaffold: cmd_in_new_dir("npx", &["--yes", "@nestjs/cli@latest", "new", "{name}", "--package-manager", "npm", "--skip-git"]),
        starter: &[README, GITIGNORE_NODE],
        conventions: Conventions {
            install: Some("npm install"),
            dev: Some("npm run start:dev"),
            build: Some("npm run build"),
            test: Some("npm test"),
            port: Some(3000),
        },
        notes: "If only the README exists, set the project up with the Nest CLI first (`npx @nestjs/cli new`).",
        skills: &["api-design", "database-schema", "write-tests", "security-review", "observability-setup", "rate-limiting-and-abuse", "secrets-management", "bugs-first-code-review"],
        ..BASE
    },
    Stack {
        id: "hono",
        name: "Hono",
        group: StackGroup::Backend,
        summary: "Tiny web framework for Node, Bun, Deno and edge runtimes",
        needs: NODE,
        scaffold: cmd("npx", &["--yes", "create-hono@latest", ".", "--template", "nodejs", "--pm", "npm", "--install"]),
        starter: &[
            README,
            GITIGNORE_NODE,
            ("package.json", "{\n  \"name\": \"{name}\",\n  \"private\": true,\n  \"type\": \"module\",\n  \"scripts\": { \"dev\": \"node --watch index.js\" },\n  \"dependencies\": { \"hono\": \"latest\", \"@hono/node-server\": \"latest\" }\n}\n"),
            ("index.js", "import { serve } from \"@hono/node-server\";\nimport { Hono } from \"hono\";\n\nconst app = new Hono();\napp.get(\"/\", (c) => c.json({ name: \"{title}\", ok: true }));\nserve({ fetch: app.fetch, port: 3000 });\n"),
        ],
        conventions: npm(3000),
        skills: &["api-design", "error-handling", "observability-setup", "rate-limiting-and-abuse", "secrets-management", "bugs-first-code-review"],
        ..BASE
    },
    Stack {
        id: "koa",
        name: "Koa",
        group: StackGroup::Backend,
        summary: "Minimal Node.js server from the Express team",
        needs: NODE,
        starter: &[
            README,
            GITIGNORE_NODE,
            ("package.json", "{\n  \"name\": \"{name}\",\n  \"private\": true,\n  \"type\": \"module\",\n  \"scripts\": { \"dev\": \"node --watch index.js\" },\n  \"dependencies\": { \"koa\": \"latest\" }\n}\n"),
            ("index.js", "import Koa from \"koa\";\n\nconst app = new Koa();\napp.use((ctx) => {\n  ctx.body = { name: \"{title}\", ok: true };\n});\napp.listen(3000);\n"),
        ],
        conventions: npm(3000),
        skills: &["api-design", "observability-setup", "rate-limiting-and-abuse", "secrets-management", "bugs-first-code-review"],
        ..BASE
    },
    Stack {
        id: "deno",
        name: "Deno",
        group: StackGroup::Backend,
        summary: "Secure TypeScript runtime with built-in tooling",
        needs: &["deno"],
        scaffold: cmd("deno", &["init"]),
        starter: &[README, ("main.ts", "Deno.serve({ port: 8000 }, () => Response.json({ name: \"{title}\", ok: true }));\n")],
        conventions: Conventions {
            install: None,
            dev: Some("deno run --watch --allow-net main.ts"),
            build: None,
            test: Some("deno test"),
            port: Some(8000),
        },
        skills: &["api-design", "write-tests", "observability-setup", "rate-limiting-and-abuse", "secrets-management", "bugs-first-code-review"],
        ..BASE
    },
    Stack {
        id: "bun",
        name: "Bun",
        group: StackGroup::Backend,
        summary: "Fast all-in-one JavaScript runtime and toolkit",
        needs: &["bun"],
        scaffold: cmd("bun", &["init", "-y"]),
        starter: &[README, ("index.ts", "Bun.serve({ port: 3000, fetch: () => Response.json({ name: \"{title}\", ok: true }) });\n")],
        conventions: Conventions {
            install: Some("bun install"),
            dev: Some("bun --watch index.ts"),
            build: None,
            test: Some("bun test"),
            port: Some(3000),
        },
        skills: &["api-design", "write-tests", "observability-setup", "rate-limiting-and-abuse", "secrets-management", "bugs-first-code-review"],
        ..BASE
    },
    Stack {
        id: "fastapi",
        name: "FastAPI",
        group: StackGroup::Backend,
        summary: "Modern Python APIs with automatic docs",
        needs: PY,
        starter: &[
            README,
            GITIGNORE_PY,
            ("requirements.txt", "fastapi\nuvicorn[standard]\n"),
            ("main.py", "from fastapi import FastAPI\n\napp = FastAPI(title=\"{title}\")\n\n\n@app.get(\"/\")\ndef root():\n    return {\"name\": \"{title}\", \"ok\": True}\n"),
        ],
        conventions: Conventions {
            install: PY_VENV,
            dev: Some(".venv/bin/uvicorn main:app --reload"),
            build: None,
            test: Some(".venv/bin/pytest"),
            port: Some(8000),
        },
        skills: &["api-design", "database-schema", "write-tests", "security-review", "observability-setup", "rate-limiting-and-abuse", "secrets-management", "bugs-first-code-review"],
        ..BASE
    },
    Stack {
        id: "django",
        name: "Django",
        group: StackGroup::Backend,
        summary: "Batteries-included Python web framework",
        needs: PY,
        starter: &[README, GITIGNORE_PY, ("requirements.txt", "django\n")],
        conventions: Conventions {
            install: PY_VENV,
            dev: Some(".venv/bin/python manage.py runserver"),
            build: None,
            test: Some(".venv/bin/python manage.py test"),
            port: Some(8000),
        },
        notes: "If manage.py doesn't exist yet, create the project with `.venv/bin/django-admin startproject {pkg} .` after installing requirements.",
        skills: &["database-schema", "auth-setup", "write-tests", "security-review", "observability-setup", "rate-limiting-and-abuse", "secrets-management", "bugs-first-code-review"],
        ..BASE
    },
    Stack {
        id: "flask",
        name: "Flask",
        group: StackGroup::Backend,
        summary: "Lightweight Python web apps",
        needs: PY,
        starter: &[
            README,
            GITIGNORE_PY,
            ("requirements.txt", "flask\n"),
            ("app.py", "from flask import Flask\n\napp = Flask(__name__)\n\n\n@app.get(\"/\")\ndef index():\n    return {\"name\": \"{title}\", \"ok\": True}\n\n\nif __name__ == \"__main__\":\n    app.run(debug=True, port=5000)\n"),
        ],
        conventions: Conventions {
            install: PY_VENV,
            dev: Some(".venv/bin/flask --app app run --debug"),
            build: None,
            test: Some(".venv/bin/pytest"),
            port: Some(5000),
        },
        skills: &["api-design", "write-tests", "observability-setup", "rate-limiting-and-abuse", "secrets-management", "bugs-first-code-review"],
        ..BASE
    },
    Stack {
        id: "rails",
        name: "Ruby on Rails",
        group: StackGroup::Backend,
        summary: "Full-stack Ruby framework",
        needs: &["rails"],
        scaffold: cmd("rails", &["new", ".", "--skip-git", "--force"]),
        starter: &[README],
        conventions: Conventions {
            install: Some("bundle install"),
            dev: Some("bin/rails server"),
            build: None,
            test: Some("bin/rails test"),
            port: Some(3000),
        },
        notes: "If only the README exists, Rails isn't installed: install Ruby and run `gem install rails`, then `rails new .`.",
        skills: &["database-schema", "write-tests", "security-review", "observability-setup", "rate-limiting-and-abuse", "secrets-management", "bugs-first-code-review"],
        ..BASE
    },
    Stack {
        id: "laravel",
        name: "Laravel",
        group: StackGroup::Backend,
        summary: "Full-stack PHP framework",
        needs: &["composer"],
        scaffold: cmd_in_new_dir("composer", &["create-project", "laravel/laravel", "{name}", "--no-interaction"]),
        starter: &[README],
        conventions: Conventions {
            install: Some("composer install"),
            dev: Some("php artisan serve"),
            build: None,
            test: Some("php artisan test"),
            port: Some(8000),
        },
        notes: "If only the README exists, install PHP and Composer, then run `composer create-project laravel/laravel .`.",
        skills: &["database-schema", "auth-setup", "write-tests", "observability-setup", "rate-limiting-and-abuse", "secrets-management", "bugs-first-code-review"],
        ..BASE
    },
    Stack {
        id: "spring-boot",
        name: "Spring Boot",
        group: StackGroup::Backend,
        summary: "Java services with Spring",
        needs: &["java"],
        starter: &[
            README,
            (".gitignore", "target/\nbuild/\n.gradle/\n.DS_Store\n"),
            ("pom.xml", "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<project xmlns=\"http://maven.apache.org/POM/4.0.0\">\n  <modelVersion>4.0.0</modelVersion>\n  <parent>\n    <groupId>org.springframework.boot</groupId>\n    <artifactId>spring-boot-starter-parent</artifactId>\n    <version>3.4.0</version>\n  </parent>\n  <groupId>com.example</groupId>\n  <artifactId>{name}</artifactId>\n  <version>0.1.0</version>\n  <dependencies>\n    <dependency>\n      <groupId>org.springframework.boot</groupId>\n      <artifactId>spring-boot-starter-web</artifactId>\n    </dependency>\n  </dependencies>\n  <build>\n    <plugins>\n      <plugin>\n        <groupId>org.springframework.boot</groupId>\n        <artifactId>spring-boot-maven-plugin</artifactId>\n      </plugin>\n    </plugins>\n  </build>\n</project>\n"),
            ("src/main/java/com/example/app/Application.java", "package com.example.app;\n\nimport org.springframework.boot.SpringApplication;\nimport org.springframework.boot.autoconfigure.SpringBootApplication;\nimport org.springframework.web.bind.annotation.GetMapping;\nimport org.springframework.web.bind.annotation.RestController;\n\n@SpringBootApplication\n@RestController\npublic class Application {\n  public static void main(String[] args) {\n    SpringApplication.run(Application.class, args);\n  }\n\n  @GetMapping(\"/\")\n  public String index() {\n    return \"{title}\";\n  }\n}\n"),
        ],
        conventions: Conventions {
            install: None,
            dev: Some("mvn spring-boot:run"),
            build: Some("mvn package"),
            test: Some("mvn test"),
            port: Some(8080),
        },
        skills: &["api-design", "write-tests", "observability-setup", "rate-limiting-and-abuse", "secrets-management", "bugs-first-code-review"],
        ..BASE
    },
    Stack {
        id: "aspnet",
        name: "ASP.NET Core",
        group: StackGroup::Backend,
        summary: "C# web APIs and apps",
        needs: &["dotnet"],
        scaffold: cmd("dotnet", &["new", "webapi", "--output", ".", "--name", "{pkg}", "--force"]),
        starter: &[README],
        conventions: Conventions {
            install: Some("dotnet restore"),
            dev: Some("dotnet watch run"),
            build: Some("dotnet build"),
            test: Some("dotnet test"),
            port: Some(5000),
        },
        notes: "If only the README exists, install the .NET SDK and run `dotnet new webapi`.",
        skills: &["api-design", "write-tests", "observability-setup", "rate-limiting-and-abuse", "secrets-management", "bugs-first-code-review"],
        ..BASE
    },
    Stack {
        id: "go-http",
        name: "Go (standard library)",
        group: StackGroup::Backend,
        summary: "A Go web server with net/http",
        needs: GO,
        starter: &[
            README,
            ("go.mod", "module {name}\n\ngo 1.22\n"),
            ("main.go", "package main\n\nimport (\n\t\"encoding/json\"\n\t\"log\"\n\t\"net/http\"\n)\n\nfunc main() {\n\thttp.HandleFunc(\"/\", func(w http.ResponseWriter, r *http.Request) {\n\t\tjson.NewEncoder(w).Encode(map[string]any{\"name\": \"{title}\", \"ok\": true})\n\t})\n\tlog.Println(\"Listening on http://localhost:8080\")\n\tlog.Fatal(http.ListenAndServe(\":8080\", nil))\n}\n"),
        ],
        conventions: Conventions {
            install: Some("go mod tidy"),
            dev: Some("go run ."),
            build: Some("go build ./..."),
            test: Some("go test ./..."),
            port: Some(8080),
        },
        skills: &["api-design", "error-handling", "write-tests", "observability-setup", "rate-limiting-and-abuse", "secrets-management", "bugs-first-code-review"],
        ..BASE
    },
    Stack {
        id: "gin",
        name: "Gin (Go)",
        group: StackGroup::Backend,
        summary: "A popular, fast Go web framework",
        needs: GO,
        starter: &[
            README,
            ("go.mod", "module {name}\n\ngo 1.22\n"),
            ("main.go", "package main\n\nimport \"github.com/gin-gonic/gin\"\n\nfunc main() {\n\tr := gin.Default()\n\tr.GET(\"/\", func(c *gin.Context) { c.JSON(200, gin.H{\"name\": \"{title}\", \"ok\": true}) })\n\tr.Run(\":8080\")\n}\n"),
        ],
        conventions: Conventions {
            install: Some("go mod tidy"),
            dev: Some("go run ."),
            build: Some("go build ./..."),
            test: Some("go test ./..."),
            port: Some(8080),
        },
        skills: &["api-design", "write-tests", "observability-setup", "rate-limiting-and-abuse", "secrets-management", "bugs-first-code-review"],
        ..BASE
    },
    Stack {
        id: "echo",
        name: "Echo (Go)",
        group: StackGroup::Backend,
        summary: "Minimal, extensible Go web framework",
        needs: GO,
        starter: &[
            README,
            ("go.mod", "module {name}\n\ngo 1.22\n"),
            ("main.go", "package main\n\nimport (\n\t\"net/http\"\n\n\t\"github.com/labstack/echo/v4\"\n)\n\nfunc main() {\n\te := echo.New()\n\te.GET(\"/\", func(c echo.Context) error { return c.JSON(http.StatusOK, map[string]any{\"name\": \"{title}\", \"ok\": true}) })\n\te.Logger.Fatal(e.Start(\":8080\"))\n}\n"),
        ],
        conventions: Conventions {
            install: Some("go mod tidy"),
            dev: Some("go run ."),
            build: Some("go build ./..."),
            test: Some("go test ./..."),
            port: Some(8080),
        },
        skills: &["api-design", "observability-setup", "rate-limiting-and-abuse", "secrets-management", "bugs-first-code-review"],
        ..BASE
    },
    Stack {
        id: "fiber",
        name: "Fiber (Go)",
        group: StackGroup::Backend,
        summary: "Express-style web framework for Go",
        needs: GO,
        starter: &[
            README,
            ("go.mod", "module {name}\n\ngo 1.22\n"),
            ("main.go", "package main\n\nimport \"github.com/gofiber/fiber/v2\"\n\nfunc main() {\n\tapp := fiber.New()\n\tapp.Get(\"/\", func(c *fiber.Ctx) error { return c.JSON(fiber.Map{\"name\": \"{title}\", \"ok\": true}) })\n\tapp.Listen(\":3000\")\n}\n"),
        ],
        conventions: Conventions {
            install: Some("go mod tidy"),
            dev: Some("go run ."),
            build: Some("go build ./..."),
            test: Some("go test ./..."),
            port: Some(3000),
        },
        skills: &["api-design", "observability-setup", "rate-limiting-and-abuse", "secrets-management", "bugs-first-code-review"],
        ..BASE
    },
    Stack {
        id: "axum",
        name: "Axum (Rust)",
        group: StackGroup::Backend,
        summary: "Ergonomic Rust web framework on Tokio",
        needs: RUST,
        starter: &[
            README,
            GITIGNORE_RUST,
            ("Cargo.toml", "[package]\nname = \"{pkg}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\naxum = \"0.8\"\ntokio = { version = \"1\", features = [\"full\"] }\nserde_json = \"1\"\n"),
            ("src/main.rs", "use axum::{routing::get, Json, Router};\n\n#[tokio::main]\nasync fn main() {\n    let app = Router::new().route(\"/\", get(|| async { Json(serde_json::json!({ \"name\": \"{title}\", \"ok\": true })) }));\n    let listener = tokio::net::TcpListener::bind(\"127.0.0.1:3000\").await.unwrap();\n    println!(\"Listening on http://localhost:3000\");\n    axum::serve(listener, app).await.unwrap();\n}\n"),
        ],
        conventions: Conventions {
            install: None,
            dev: Some("cargo run"),
            build: Some("cargo build --release"),
            test: Some("cargo test"),
            port: Some(3000),
        },
        skills: &["api-design", "error-handling", "write-tests", "observability-setup", "rate-limiting-and-abuse", "secrets-management", "bugs-first-code-review"],
        ..BASE
    },
    Stack {
        id: "actix",
        name: "Actix Web (Rust)",
        group: StackGroup::Backend,
        summary: "High-performance Rust web framework",
        needs: RUST,
        starter: &[
            README,
            GITIGNORE_RUST,
            ("Cargo.toml", "[package]\nname = \"{pkg}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nactix-web = \"4\"\n"),
            ("src/main.rs", "use actix_web::{get, App, HttpServer, Responder};\n\n#[get(\"/\")]\nasync fn index() -> impl Responder {\n    \"{title}\"\n}\n\n#[actix_web::main]\nasync fn main() -> std::io::Result<()> {\n    HttpServer::new(|| App::new().service(index)).bind((\"127.0.0.1\", 8080))?.run().await\n}\n"),
        ],
        conventions: Conventions {
            install: None,
            dev: Some("cargo run"),
            build: Some("cargo build --release"),
            test: Some("cargo test"),
            port: Some(8080),
        },
        skills: &["api-design", "write-tests", "observability-setup", "rate-limiting-and-abuse", "secrets-management", "bugs-first-code-review"],
        ..BASE
    },
    Stack {
        id: "phoenix",
        name: "Phoenix (Elixir)",
        group: StackGroup::Backend,
        summary: "Real-time web apps with Elixir",
        needs: &["mix"],
        scaffold: cmd_in_new_dir("mix", &["phx.new", "{name}", "--app", "{pkg}", "--no-install"]),
        starter: &[README],
        conventions: Conventions {
            install: Some("mix deps.get"),
            dev: Some("mix phx.server"),
            build: None,
            test: Some("mix test"),
            port: Some(4000),
        },
        notes: "If only the README exists, install Elixir and the Phoenix generator (`mix archive.install hex phx_new`).",
        skills: &["database-schema", "write-tests", "observability-setup", "rate-limiting-and-abuse", "secrets-management", "bugs-first-code-review"],
        ..BASE
    },
    // ------------------------------------------------------------ mobile
    Stack {
        id: "expo",
        name: "Expo (React Native)",
        group: StackGroup::Mobile,
        summary: "iOS and Android apps in React Native",
        needs: NODE,
        scaffold: cmd("npx", &["--yes", "create-expo-app@latest", ".", "--template", "blank-typescript", "--yes"]),
        starter: &[README, GITIGNORE_NODE],
        conventions: Conventions {
            install: Some("npm install"),
            dev: Some("npx expo start"),
            build: None,
            test: None,
            port: Some(8081),
        },
        notes: "Test on a phone with Expo Go or in the iOS Simulator. If only the README exists, run `npx create-expo-app .` first.",
        skills: &["mobile-ui", "accessibility-audit", "expo-react-native", "app-store-release"],
        ..BASE
    },
    Stack {
        id: "flutter",
        name: "Flutter",
        group: StackGroup::Mobile,
        summary: "iOS, Android, web and desktop from one Dart codebase",
        needs: &["flutter"],
        scaffold: cmd("flutter", &["create", "--project-name", "{pkg}", "."]),
        starter: &[README],
        conventions: Conventions {
            install: Some("flutter pub get"),
            dev: Some("flutter run"),
            build: None,
            test: Some("flutter test"),
            port: None,
        },
        notes: "If only the README exists, install Flutter and run `flutter create .`.",
        skills: &["mobile-ui", "write-tests", "flutter-app", "app-store-release"],
        ..BASE
    },
    Stack {
        id: "swiftui-ios",
        name: "SwiftUI (iOS)",
        group: StackGroup::Mobile,
        summary: "Native iPhone and iPad app",
        needs: &["swift"],
        starter: &[
            README,
            ("project.yml", "name: {pkg}\noptions:\n  bundleIdPrefix: com.example\ntargets:\n  {pkg}:\n    type: application\n    platform: iOS\n    deploymentTarget: \"17.0\"\n    sources: [Sources]\n    info:\n      path: Sources/Info.plist\n      properties:\n        UILaunchScreen: {}\n"),
            ("Sources/App.swift", "import SwiftUI\n\n@main\nstruct MainApp: App {\n    var body: some Scene {\n        WindowGroup {\n            Text(\"{title}\")\n                .font(.largeTitle)\n        }\n    }\n}\n"),
        ],
        notes: "Generate the Xcode project with XcodeGen (`xcodegen generate`) or create one in Xcode around Sources/. Build and run in the iOS Simulator.",
        skills: &["mobile-ui", "accessibility-audit", "swiftui-app", "app-store-release"],
        ..BASE
    },
    Stack {
        id: "android-compose",
        name: "Jetpack Compose (Android)",
        group: StackGroup::Mobile,
        summary: "Native Android app in Kotlin",
        starter: &[README],
        notes: "Set the project up with Android Studio's Empty Activity (Compose) template, or write a minimal Gradle Kotlin project here. Needs the Android SDK.",
        skills: &["mobile-ui", "accessibility-audit", "app-store-release"],
        ..BASE
    },
    Stack {
        id: "ionic",
        name: "Ionic (React)",
        group: StackGroup::Mobile,
        summary: "Mobile apps from web tech, with Capacitor",
        needs: NODE,
        scaffold: cmd_in_new_dir("npx", &["--yes", "@ionic/cli@latest", "start", "{name}", "blank", "--type=react", "--no-git", "--no-interactive"]),
        starter: &[README, GITIGNORE_NODE],
        conventions: Conventions {
            install: Some("npm install"),
            dev: Some("npx ionic serve"),
            build: Some("npm run build"),
            test: None,
            port: Some(8100),
        },
        skills: &["mobile-ui", "frontend-design", "pwa-offline"],
        ..BASE
    },
    // ----------------------------------------------------------- desktop
    Stack {
        id: "tauri",
        name: "Tauri",
        group: StackGroup::Desktop,
        summary: "Small, fast desktop apps with a web UI and Rust",
        needs: &["node", "cargo"],
        scaffold: cmd_in_new_dir("npx", &["--yes", "create-tauri-app@latest", "{name}", "--template", "react-ts", "--manager", "npm", "--yes"]),
        starter: &[README],
        conventions: Conventions {
            install: Some("npm install"),
            dev: Some("npm run tauri dev"),
            build: Some("npm run tauri build"),
            test: None,
            port: None,
        },
        notes: "If only the README exists, run `npm create tauri-app@latest` first. Needs Node.js and Rust.",
        skills: &["frontend-design", "security-review"],
        ..BASE
    },
    Stack {
        id: "electron",
        name: "Electron",
        group: StackGroup::Desktop,
        summary: "Cross-platform desktop apps with web tech",
        needs: NODE,
        scaffold: cmd_in_new_dir("npx", &["--yes", "create-electron-app@latest", "{name}", "--template=vite-typescript"]),
        starter: &[
            README,
            GITIGNORE_NODE,
            ("package.json", "{\n  \"name\": \"{name}\",\n  \"private\": true,\n  \"main\": \"main.js\",\n  \"scripts\": { \"dev\": \"electron .\" },\n  \"devDependencies\": { \"electron\": \"latest\" }\n}\n"),
            ("main.js", "const { app, BrowserWindow } = require(\"electron\");\n\napp.whenReady().then(() => {\n  const win = new BrowserWindow({ width: 900, height: 640 });\n  win.loadFile(\"index.html\");\n});\napp.on(\"window-all-closed\", () => app.quit());\n"),
            ("index.html", "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>{title}</title></head><body><h1>{title}</h1></body></html>\n"),
        ],
        conventions: Conventions {
            install: Some("npm install"),
            dev: Some("npm run dev"),
            build: None,
            test: None,
            port: None,
        },
        skills: &["frontend-design", "security-review"],
        ..BASE
    },
    Stack {
        id: "wails",
        name: "Wails (Go)",
        group: StackGroup::Desktop,
        summary: "Desktop apps with Go and a web frontend",
        needs: &["wails"],
        scaffold: cmd_in_new_dir("wails", &["init", "-n", "{name}", "-t", "react-ts"]),
        starter: &[README],
        conventions: Conventions {
            install: None,
            dev: Some("wails dev"),
            build: Some("wails build"),
            test: None,
            port: None,
        },
        skills: &["frontend-design"],
        ..BASE
    },
    Stack {
        id: "swiftui-macos",
        name: "SwiftUI (macOS)",
        group: StackGroup::Desktop,
        summary: "Native Mac app as a Swift package",
        needs: &["swift"],
        starter: &[
            README,
            (".gitignore", ".build/\n.DS_Store\n"),
            ("Package.swift", "// swift-tools-version:5.9\nimport PackageDescription\n\nlet package = Package(\n    name: \"{pkg}\",\n    platforms: [.macOS(.v14)],\n    targets: [.executableTarget(name: \"{pkg}\", path: \"Sources\")]\n)\n"),
            ("Sources/App.swift", "import SwiftUI\n\n@main\nstruct MainApp: App {\n    var body: some Scene {\n        WindowGroup {\n            Text(\"{title}\")\n                .font(.largeTitle)\n                .padding(40)\n        }\n    }\n}\n"),
        ],
        conventions: Conventions {
            install: None,
            dev: Some("swift run"),
            build: Some("swift build -c release"),
            test: Some("swift test"),
            port: None,
        },
        skills: &["mobile-ui", "accessibility-audit", "swiftui-app"],
        ..BASE
    },
    Stack {
        id: "dotnet-maui",
        name: ".NET MAUI",
        group: StackGroup::Desktop,
        summary: "C# apps for Windows, macOS, iOS and Android",
        needs: &["dotnet"],
        scaffold: cmd("dotnet", &["new", "maui", "--output", ".", "--name", "{pkg}", "--force"]),
        starter: &[README],
        conventions: Conventions {
            install: Some("dotnet restore"),
            dev: Some("dotnet build -t:Run -f net9.0-maccatalyst"),
            build: Some("dotnet build"),
            test: None,
            port: None,
        },
        notes: "Needs the .NET SDK with the MAUI workload (`dotnet workload install maui`).",
        skills: &["mobile-ui"],
        ..BASE
    },
    // ------------------------------------------------- cli and libraries
    Stack {
        id: "node-cli",
        name: "Node.js command-line tool",
        group: StackGroup::Cli,
        summary: "A CLI you can run with npx",
        needs: NODE,
        starter: &[
            README,
            GITIGNORE_NODE,
            ("package.json", "{\n  \"name\": \"{name}\",\n  \"version\": \"0.1.0\",\n  \"type\": \"module\",\n  \"bin\": { \"{name}\": \"bin/cli.js\" },\n  \"scripts\": { \"dev\": \"node bin/cli.js\", \"test\": \"node --test\" }\n}\n"),
            ("bin/cli.js", "#!/usr/bin/env node\nconst [, , ...args] = process.argv;\nconsole.log(\"{title}\", args.join(\" \"));\n"),
        ],
        conventions: Conventions {
            install: Some("npm install"),
            dev: Some("node bin/cli.js"),
            build: None,
            test: Some("npm test"),
            port: None,
        },
        skills: &["write-tests", "readme", "error-handling", "shell-script-safety", "dev-environment-repro"],
        ..BASE
    },
    Stack {
        id: "python-cli",
        name: "Python command-line tool (Typer)",
        group: StackGroup::Cli,
        summary: "A friendly Python CLI",
        needs: PY,
        starter: &[
            README,
            GITIGNORE_PY,
            ("requirements.txt", "typer\npytest\n"),
            ("{pkg}/__init__.py", ""),
            ("{pkg}/__main__.py", "import typer\n\napp = typer.Typer(help=\"{title}\")\n\n\n@app.command()\ndef hello(who: str = \"world\"):\n    \"\"\"Say hello.\"\"\"\n    print(f\"Hello, {who}!\")\n\n\nif __name__ == \"__main__\":\n    app()\n"),
        ],
        conventions: Conventions {
            install: PY_VENV,
            dev: Some(".venv/bin/python -m {pkg} --help"),
            build: None,
            test: Some(".venv/bin/pytest"),
            port: None,
        },
        skills: &["write-tests", "readme", "shell-script-safety", "dev-environment-repro"],
        ..BASE
    },
    Stack {
        id: "rust-cli",
        name: "Rust command-line tool (clap)",
        group: StackGroup::Cli,
        summary: "A fast, single-binary CLI",
        needs: RUST,
        starter: &[
            README,
            GITIGNORE_RUST,
            ("Cargo.toml", "[package]\nname = \"{pkg}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nclap = { version = \"4\", features = [\"derive\"] }\n"),
            ("src/main.rs", "use clap::Parser;\n\n/// {title}\n#[derive(Parser)]\nstruct Args {\n    /// Who to greet\n    #[arg(default_value = \"world\")]\n    name: String,\n}\n\nfn main() {\n    let args = Args::parse();\n    println!(\"Hello, {}!\", args.name);\n}\n"),
        ],
        conventions: Conventions {
            install: None,
            dev: Some("cargo run -- --help"),
            build: Some("cargo build --release"),
            test: Some("cargo test"),
            port: None,
        },
        skills: &["write-tests", "readme", "error-handling", "shell-script-safety", "dev-environment-repro"],
        ..BASE
    },
    Stack {
        id: "go-cli",
        name: "Go command-line tool (Cobra)",
        group: StackGroup::Cli,
        summary: "A Go CLI with subcommands",
        needs: GO,
        starter: &[
            README,
            ("go.mod", "module {name}\n\ngo 1.22\n"),
            ("main.go", "package main\n\nimport (\n\t\"fmt\"\n\n\t\"github.com/spf13/cobra\"\n)\n\nfunc main() {\n\troot := &cobra.Command{Use: \"{name}\", Short: \"{title}\", Run: func(cmd *cobra.Command, args []string) { fmt.Println(\"{title}\") }}\n\troot.Execute()\n}\n"),
        ],
        conventions: Conventions {
            install: Some("go mod tidy"),
            dev: Some("go run . --help"),
            build: Some("go build ./..."),
            test: Some("go test ./..."),
            port: None,
        },
        skills: &["write-tests", "readme", "shell-script-safety", "dev-environment-repro"],
        ..BASE
    },
    Stack {
        id: "npm-package",
        name: "npm package",
        group: StackGroup::Cli,
        summary: "A JavaScript library to publish on npm",
        needs: NODE,
        starter: &[
            README,
            GITIGNORE_NODE,
            ("package.json", "{\n  \"name\": \"{name}\",\n  \"version\": \"0.1.0\",\n  \"type\": \"module\",\n  \"exports\": \"./index.js\",\n  \"scripts\": { \"test\": \"node --test\" }\n}\n"),
            ("index.js", "export function hello(who = \"world\") {\n  return `Hello, ${who}!`;\n}\n"),
            ("index.test.js", "import { test } from \"node:test\";\nimport assert from \"node:assert/strict\";\nimport { hello } from \"./index.js\";\n\ntest(\"hello\", () => assert.equal(hello(\"you\"), \"Hello, you!\"));\n"),
        ],
        conventions: Conventions {
            install: Some("npm install"),
            dev: None,
            build: None,
            test: Some("npm test"),
            port: None,
        },
        skills: &["write-tests", "readme", "changelog"],
        ..BASE
    },
    Stack {
        id: "python-package",
        name: "Python package",
        group: StackGroup::Cli,
        summary: "A Python library with tests",
        needs: PY,
        starter: &[
            README,
            GITIGNORE_PY,
            ("pyproject.toml", "[project]\nname = \"{name}\"\nversion = \"0.1.0\"\ndescription = \"{title}\"\nrequires-python = \">=3.10\"\n\n[build-system]\nrequires = [\"hatchling\"]\nbuild-backend = \"hatchling.build\"\n"),
            ("src/{pkg}/__init__.py", "def hello(who: str = \"world\") -> str:\n    return f\"Hello, {who}!\"\n"),
            ("tests/test_hello.py", "from {pkg} import hello\n\n\ndef test_hello():\n    assert hello(\"you\") == \"Hello, you!\"\n"),
            ("requirements.txt", "pytest\n-e .\n"),
        ],
        conventions: Conventions {
            install: PY_VENV,
            dev: None,
            build: None,
            test: Some(".venv/bin/pytest"),
            port: None,
        },
        skills: &["write-tests", "readme", "changelog"],
        ..BASE
    },
    Stack {
        id: "rust-crate",
        name: "Rust library (crate)",
        group: StackGroup::Cli,
        summary: "A Rust library with tests",
        needs: RUST,
        scaffold: cmd("cargo", &["init", "--lib", "--name", "{pkg}", "--vcs", "none"]),
        starter: &[
            README,
            GITIGNORE_RUST,
            ("Cargo.toml", "[package]\nname = \"{pkg}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
            ("src/lib.rs", "pub fn hello(who: &str) -> String {\n    format!(\"Hello, {who}!\")\n}\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn hello() {\n        assert_eq!(super::hello(\"you\"), \"Hello, you!\");\n    }\n}\n"),
        ],
        conventions: Conventions {
            install: None,
            dev: None,
            build: Some("cargo build"),
            test: Some("cargo test"),
            port: None,
        },
        skills: &["write-tests", "readme"],
        ..BASE
    },
    // ------------------------------------------------------------- games
    Stack {
        id: "phaser",
        name: "Phaser",
        group: StackGroup::Games,
        summary: "2D browser games",
        needs: NODE,
        starter: &[
            README,
            GITIGNORE_NODE,
            ("package.json", "{\n  \"name\": \"{name}\",\n  \"private\": true,\n  \"type\": \"module\",\n  \"scripts\": { \"dev\": \"vite\", \"build\": \"vite build\" },\n  \"dependencies\": { \"phaser\": \"latest\" },\n  \"devDependencies\": { \"vite\": \"latest\" }\n}\n"),
            ("index.html", VITE_INDEX_JS),
            ("src/main.js", "import Phaser from \"phaser\";\n\nclass Main extends Phaser.Scene {\n  create() {\n    this.add.text(40, 40, \"{title}\", { fontSize: \"32px\", color: \"#ffffff\" });\n  }\n}\n\nnew Phaser.Game({ type: Phaser.AUTO, width: 800, height: 600, parent: \"app\", scene: Main });\n"),
        ],
        conventions: npm(5173),
        skills: &["game-loop", "performance", "game-feel-and-juice", "level-design"],
        ..BASE
    },
    Stack {
        id: "threejs-game",
        name: "Three.js game",
        group: StackGroup::Games,
        summary: "3D browser games with Three.js",
        needs: NODE,
        starter: &[
            README,
            GITIGNORE_NODE,
            ("package.json", "{\n  \"name\": \"{name}\",\n  \"private\": true,\n  \"type\": \"module\",\n  \"scripts\": { \"dev\": \"vite\", \"build\": \"vite build\" },\n  \"dependencies\": { \"three\": \"latest\" },\n  \"devDependencies\": { \"vite\": \"latest\" }\n}\n"),
            ("index.html", VITE_INDEX_JS),
            ("src/main.js", "import * as THREE from \"three\";\n\nconst scene = new THREE.Scene();\nconst camera = new THREE.PerspectiveCamera(70, innerWidth / innerHeight, 0.1, 200);\ncamera.position.set(0, 2, 6);\nconst renderer = new THREE.WebGLRenderer({ antialias: true });\nrenderer.setSize(innerWidth, innerHeight);\ndocument.querySelector(\"#app\").appendChild(renderer.domElement);\nscene.add(new THREE.HemisphereLight(0xffffff, 0x444444, 2));\nconst player = new THREE.Mesh(new THREE.BoxGeometry(), new THREE.MeshStandardMaterial({ color: 0x44aa88 }));\nscene.add(player);\nconst keys = new Set();\naddEventListener(\"keydown\", (e) => keys.add(e.key));\naddEventListener(\"keyup\", (e) => keys.delete(e.key));\nrenderer.setAnimationLoop(() => {\n  if (keys.has(\"ArrowLeft\")) player.position.x -= 0.1;\n  if (keys.has(\"ArrowRight\")) player.position.x += 0.1;\n  renderer.render(scene, camera);\n});\n"),
        ],
        conventions: npm(5173),
        skills: &["threejs-scene", "game-loop", "performance", "game-feel-and-juice", "react-three-fiber-scenes", "webgl-shader-effects"],
        ..BASE
    },
    Stack {
        id: "babylon",
        name: "Babylon.js",
        group: StackGroup::Games,
        summary: "3D games and experiences in the browser",
        needs: NODE,
        starter: &[
            README,
            GITIGNORE_NODE,
            ("package.json", "{\n  \"name\": \"{name}\",\n  \"private\": true,\n  \"type\": \"module\",\n  \"scripts\": { \"dev\": \"vite\", \"build\": \"vite build\" },\n  \"dependencies\": { \"@babylonjs/core\": \"latest\" },\n  \"devDependencies\": { \"vite\": \"latest\" }\n}\n"),
            ("index.html", "<!doctype html>\n<html lang=\"en\">\n  <head><meta charset=\"UTF-8\" /><title>{title}</title><style>html,body,canvas{margin:0;width:100%;height:100%}</style></head>\n  <body><canvas id=\"scene\"></canvas><script type=\"module\" src=\"/src/main.js\"></script></body>\n</html>\n"),
            ("src/main.js", "import { Engine, Scene, ArcRotateCamera, HemisphericLight, MeshBuilder, Vector3 } from \"@babylonjs/core\";\n\nconst canvas = document.getElementById(\"scene\");\nconst engine = new Engine(canvas, true);\nconst scene = new Scene(engine);\nconst camera = new ArcRotateCamera(\"cam\", Math.PI / 4, Math.PI / 3, 6, Vector3.Zero(), scene);\ncamera.attachControl(canvas, true);\nnew HemisphericLight(\"light\", new Vector3(0, 1, 0), scene);\nMeshBuilder.CreateBox(\"box\", {}, scene);\nengine.runRenderLoop(() => scene.render());\naddEventListener(\"resize\", () => engine.resize());\n"),
        ],
        conventions: npm(5173),
        skills: &["threejs-scene", "game-loop", "game-feel-and-juice", "level-design"],
        ..BASE
    },
    Stack {
        id: "pygame",
        name: "Pygame",
        group: StackGroup::Games,
        summary: "2D games in Python",
        needs: PY,
        starter: &[
            README,
            GITIGNORE_PY,
            ("requirements.txt", "pygame\n"),
            ("main.py", "import pygame\n\npygame.init()\nscreen = pygame.display.set_mode((800, 600))\npygame.display.set_caption(\"{title}\")\nclock = pygame.time.Clock()\nrunning = True\nwhile running:\n    for event in pygame.event.get():\n        if event.type == pygame.QUIT:\n            running = False\n    screen.fill((20, 20, 30))\n    pygame.display.flip()\n    clock.tick(60)\npygame.quit()\n"),
        ],
        conventions: Conventions {
            install: PY_VENV,
            dev: Some(".venv/bin/python main.py"),
            build: None,
            test: None,
            port: None,
        },
        skills: &["game-loop", "game-feel-and-juice", "level-design"],
        ..BASE
    },
    Stack {
        id: "bevy",
        name: "Bevy (Rust)",
        group: StackGroup::Games,
        summary: "Data-driven game engine in Rust",
        needs: RUST,
        starter: &[
            README,
            GITIGNORE_RUST,
            ("Cargo.toml", "[package]\nname = \"{pkg}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nbevy = \"0.15\"\n"),
            ("src/main.rs", "use bevy::prelude::*;\n\nfn main() {\n    App::new().add_plugins(DefaultPlugins).add_systems(Startup, setup).run();\n}\n\nfn setup(mut commands: Commands) {\n    commands.spawn(Camera2d);\n    commands.spawn(Text2d::new(\"{title}\"));\n}\n"),
        ],
        conventions: Conventions {
            install: None,
            dev: Some("cargo run"),
            build: Some("cargo build --release"),
            test: Some("cargo test"),
            port: None,
        },
        notes: "Bevy's first build takes several minutes.",
        skills: &["game-loop", "performance", "game-feel-and-juice", "level-design"],
        ..BASE
    },
    Stack {
        id: "godot",
        name: "Godot",
        group: StackGroup::Games,
        summary: "Free 2D/3D game engine (GDScript)",
        needs: &["godot"],
        starter: &[
            README,
            (".gitignore", ".godot/\n.DS_Store\n"),
            ("project.godot", "config_version=5\n\n[application]\n\nconfig/name=\"{title}\"\nrun/main_scene=\"res://main.tscn\"\n"),
            ("main.tscn", "[gd_scene load_steps=2 format=3]\n\n[ext_resource type=\"Script\" path=\"res://main.gd\" id=\"1\"]\n\n[node name=\"Main\" type=\"Node2D\"]\nscript = ExtResource(\"1\")\n"),
            ("main.gd", "extends Node2D\n\nfunc _ready():\n\tprint(\"{title} is running\")\n"),
        ],
        conventions: Conventions {
            install: None,
            dev: Some("godot --path ."),
            build: None,
            test: None,
            port: None,
        },
        notes: "Open the folder in the Godot editor to edit scenes visually.",
        skills: &["game-loop", "game-feel-and-juice", "level-design"],
        ..BASE
    },
    // -------------------------------------------------------------- data
    Stack {
        id: "jupyter",
        name: "Jupyter notebooks",
        group: StackGroup::Data,
        summary: "Explore data in notebooks",
        needs: PY,
        starter: &[
            README,
            GITIGNORE_PY,
            ("requirements.txt", "jupyterlab\npandas\nmatplotlib\n"),
            ("analysis.ipynb", "{\n \"cells\": [\n  {\"cell_type\": \"markdown\", \"metadata\": {}, \"source\": [\"# {title}\"]},\n  {\"cell_type\": \"code\", \"execution_count\": null, \"metadata\": {}, \"outputs\": [], \"source\": [\"import pandas as pd\"]}\n ],\n \"metadata\": {},\n \"nbformat\": 4,\n \"nbformat_minor\": 5\n}\n"),
            ("data/README.md", "Put data files here.\n"),
        ],
        conventions: Conventions {
            install: PY_VENV,
            dev: Some(".venv/bin/jupyter lab --no-browser --port 8888"),
            build: None,
            test: None,
            port: Some(8888),
        },
        skills: &["data-analysis", "charts", "spreadsheet-cleanup", "data-scripts", "forecasting-basics"],
        ..BASE
    },
    Stack {
        id: "streamlit",
        name: "Streamlit",
        group: StackGroup::Data,
        summary: "Data apps and dashboards in pure Python",
        needs: PY,
        starter: &[
            README,
            GITIGNORE_PY,
            ("requirements.txt", "streamlit\npandas\n"),
            ("app.py", "import streamlit as st\n\nst.title(\"{title}\")\nst.write(\"Edit app.py to build your dashboard.\")\n"),
        ],
        conventions: Conventions {
            install: PY_VENV,
            dev: Some(".venv/bin/streamlit run app.py --server.headless true"),
            build: None,
            test: None,
            port: Some(8501),
        },
        skills: &["data-analysis", "charts", "dashboard-design", "data-scripts"],
        ..BASE
    },
    Stack {
        id: "gradio",
        name: "Gradio",
        group: StackGroup::Data,
        summary: "Quick web UIs for models and scripts",
        needs: PY,
        starter: &[
            README,
            GITIGNORE_PY,
            ("requirements.txt", "gradio\n"),
            ("app.py", "import gradio as gr\n\n\ndef greet(who):\n    return f\"Hello, {who}!\"\n\n\ngr.Interface(fn=greet, inputs=\"text\", outputs=\"text\", title=\"{title}\").launch()\n"),
        ],
        conventions: Conventions {
            install: PY_VENV,
            dev: Some(".venv/bin/python app.py"),
            build: None,
            test: None,
            port: Some(7860),
        },
        skills: &["data-analysis", "llm-evals"],
        ..BASE
    },
    Stack {
        id: "pandas-analysis",
        name: "Data analysis (pandas)",
        group: StackGroup::Data,
        summary: "Clean, analyze and chart spreadsheets and CSVs",
        needs: PY,
        starter: &[
            README,
            GITIGNORE_PY,
            ("requirements.txt", "pandas\nmatplotlib\nopenpyxl\n"),
            ("analyze.py", "\"\"\"{title}: load the files in inputs/ and summarize them.\"\"\"\nfrom pathlib import Path\n\nimport pandas as pd\n\nfor path in sorted(Path(\"inputs\").glob(\"*\")):\n    if path.suffix.lower() in {\".csv\", \".xlsx\"}:\n        df = pd.read_csv(path) if path.suffix.lower() == \".csv\" else pd.read_excel(path)\n        print(path.name, df.shape)\n        print(df.describe(include=\"all\").head())\n"),
        ],
        conventions: Conventions {
            install: PY_VENV,
            dev: Some(".venv/bin/python analyze.py"),
            build: None,
            test: None,
            port: None,
        },
        skills: &["data-analysis", "spreadsheet-cleanup", "charts", "pdf-report", "data-scripts", "ab-test-analysis"],
        ..BASE
    },
    Stack {
        id: "pytorch",
        name: "PyTorch",
        group: StackGroup::Data,
        summary: "Train and evaluate machine-learning models",
        needs: PY,
        starter: &[
            README,
            GITIGNORE_PY,
            ("requirements.txt", "torch\nnumpy\n"),
            ("train.py", "import torch\n\nmodel = torch.nn.Linear(1, 1)\nopt = torch.optim.SGD(model.parameters(), lr=0.1)\nx = torch.linspace(0, 1, 32).unsqueeze(1)\ny = 2 * x + 1\nfor step in range(200):\n    loss = torch.nn.functional.mse_loss(model(x), y)\n    opt.zero_grad()\n    loss.backward()\n    opt.step()\nprint(\"{title}: final loss\", loss.item())\n"),
        ],
        conventions: Conventions {
            install: PY_VENV,
            dev: Some(".venv/bin/python train.py"),
            build: None,
            test: None,
            port: None,
        },
        skills: &["data-analysis", "write-tests", "llm-evals"],
        ..BASE
    },
    Stack {
        id: "python-automation",
        name: "Python automation script",
        group: StackGroup::Data,
        summary: "Scripts that rename, convert or tidy files",
        needs: PY,
        starter: &[
            README,
            GITIGNORE_PY,
            ("requirements.txt", ""),
            ("run.py", "\"\"\"{title}: a small automation. Reads from inputs/, writes to outputs/.\"\"\"\nfrom pathlib import Path\n\nout = Path(\"outputs\")\nout.mkdir(exist_ok=True)\nfor path in sorted(Path(\"inputs\").glob(\"*\")):\n    print(\"would process\", path.name)\n"),
        ],
        conventions: Conventions {
            install: PY_VENV,
            dev: Some(".venv/bin/python run.py"),
            build: None,
            test: None,
            port: None,
        },
        notes: "Never delete or overwrite the user's files: read from inputs/ and write results to outputs/.",
        skills: &["error-handling", "readme", "shell-script-safety", "data-scripts"],
        ..BASE
    },
    // ------------------------------------------------ extensions and bots
    Stack {
        id: "chrome-extension",
        name: "Chrome extension",
        group: StackGroup::Extensions,
        summary: "A Manifest V3 browser extension",
        starter: &[
            README,
            ("manifest.json", "{\n  \"manifest_version\": 3,\n  \"name\": \"{title}\",\n  \"version\": \"0.1.0\",\n  \"action\": { \"default_popup\": \"popup.html\" },\n  \"background\": { \"service_worker\": \"background.js\" },\n  \"permissions\": []\n}\n"),
            ("popup.html", "<!doctype html>\n<html><head><meta charset=\"utf-8\"><style>body{width:280px;font-family:system-ui;padding:12px}</style></head>\n<body><h1>{title}</h1><script src=\"popup.js\"></script></body></html>\n"),
            ("popup.js", "console.log(\"{title} popup opened\");\n"),
            ("background.js", "chrome.runtime.onInstalled.addListener(() => console.log(\"{title} installed\"));\n"),
        ],
        notes: "Load it from chrome://extensions with Developer mode → Load unpacked. Ask for as few permissions as possible.",
        skills: &["browser-extension", "security-review"],
        ..BASE
    },
    Stack {
        id: "vscode-extension",
        name: "VS Code extension",
        group: StackGroup::Extensions,
        summary: "Commands and views for Visual Studio Code",
        needs: NODE,
        starter: &[
            README,
            GITIGNORE_NODE,
            ("package.json", "{\n  \"name\": \"{name}\",\n  \"displayName\": \"{title}\",\n  \"version\": \"0.1.0\",\n  \"engines\": { \"vscode\": \"^1.90.0\" },\n  \"main\": \"./extension.js\",\n  \"activationEvents\": [],\n  \"contributes\": { \"commands\": [{ \"command\": \"{name}.hello\", \"title\": \"{title}: Hello\" }] }\n}\n"),
            ("extension.js", "const vscode = require(\"vscode\");\n\nfunction activate(context) {\n  context.subscriptions.push(\n    vscode.commands.registerCommand(\"{name}.hello\", () => vscode.window.showInformationMessage(\"Hello from {title}\")),\n  );\n}\n\nmodule.exports = { activate, deactivate() {} };\n"),
        ],
        notes: "Run it with F5 (Extension Development Host) after opening the folder in VS Code.",
        skills: &["browser-extension", "write-tests"],
        ..BASE
    },
    Stack {
        id: "discord-bot",
        name: "Discord bot",
        group: StackGroup::Extensions,
        summary: "Slash-command bot with discord.js",
        needs: NODE,
        starter: &[
            README,
            GITIGNORE_NODE,
            ("package.json", "{\n  \"name\": \"{name}\",\n  \"private\": true,\n  \"type\": \"module\",\n  \"scripts\": { \"dev\": \"node --watch index.js\" },\n  \"dependencies\": { \"discord.js\": \"latest\" }\n}\n"),
            ("index.js", "import { Client, GatewayIntentBits } from \"discord.js\";\n\nconst client = new Client({ intents: [GatewayIntentBits.Guilds] });\nclient.once(\"ready\", () => console.log(`{title} is online as ${client.user.tag}`));\nclient.login(process.env.DISCORD_TOKEN);\n"),
            (".env.example", "DISCORD_TOKEN=\n"),
        ],
        conventions: Conventions {
            install: Some("npm install"),
            dev: Some("npm run dev"),
            build: None,
            test: None,
            port: None,
        },
        notes: "The bot token goes in .env (never committed); the user creates the bot in the Discord Developer Portal.",
        skills: &["bot-commands", "error-handling", "rate-limiting-and-abuse", "secrets-management"],
        ..BASE
    },
    Stack {
        id: "slack-bot",
        name: "Slack app",
        group: StackGroup::Extensions,
        summary: "Slack bot with Bolt for JavaScript",
        needs: NODE,
        starter: &[
            README,
            GITIGNORE_NODE,
            ("package.json", "{\n  \"name\": \"{name}\",\n  \"private\": true,\n  \"type\": \"module\",\n  \"scripts\": { \"dev\": \"node --watch app.js\" },\n  \"dependencies\": { \"@slack/bolt\": \"latest\" }\n}\n"),
            ("app.js", "import bolt from \"@slack/bolt\";\n\nconst app = new bolt.App({ token: process.env.SLACK_BOT_TOKEN, appToken: process.env.SLACK_APP_TOKEN, socketMode: true });\napp.message(\"hello\", async ({ say }) => say(\"Hello from {title}\"));\nawait app.start();\nconsole.log(\"{title} is running\");\n"),
            (".env.example", "SLACK_BOT_TOKEN=\nSLACK_APP_TOKEN=\n"),
        ],
        conventions: Conventions {
            install: Some("npm install"),
            dev: Some("npm run dev"),
            build: None,
            test: None,
            port: None,
        },
        notes: "Tokens go in .env (never committed); the user creates the app at api.slack.com.",
        skills: &["bot-commands", "error-handling", "webhooks-integration", "secrets-management"],
        ..BASE
    },
    Stack {
        id: "telegram-bot",
        name: "Telegram bot",
        group: StackGroup::Extensions,
        summary: "Telegram bot with grammY",
        needs: NODE,
        starter: &[
            README,
            GITIGNORE_NODE,
            ("package.json", "{\n  \"name\": \"{name}\",\n  \"private\": true,\n  \"type\": \"module\",\n  \"scripts\": { \"dev\": \"node --watch bot.js\" },\n  \"dependencies\": { \"grammy\": \"latest\" }\n}\n"),
            ("bot.js", "import { Bot } from \"grammy\";\n\nconst bot = new Bot(process.env.TELEGRAM_TOKEN);\nbot.command(\"start\", (ctx) => ctx.reply(\"Hello from {title}\"));\nbot.start();\n"),
            (".env.example", "TELEGRAM_TOKEN=\n"),
        ],
        conventions: Conventions {
            install: Some("npm install"),
            dev: Some("npm run dev"),
            build: None,
            test: None,
            port: None,
        },
        notes: "The token comes from @BotFather and goes in .env (never committed).",
        skills: &["bot-commands", "webhooks-integration", "secrets-management"],
        ..BASE
    },
    // ------------------------------------------------- docs and infra
    Stack {
        id: "mdbook",
        name: "Book (mdBook)",
        group: StackGroup::Docs,
        summary: "A book or manual from Markdown",
        needs: &["mdbook"],
        starter: &[
            README,
            ("book.toml", "[book]\ntitle = \"{title}\"\nsrc = \"src\"\n"),
            ("src/SUMMARY.md", "# Summary\n\n- [Introduction](./introduction.md)\n"),
            ("src/introduction.md", "# {title}\n"),
        ],
        conventions: Conventions {
            install: None,
            dev: Some("mdbook serve --port 3000"),
            build: Some("mdbook build"),
            test: None,
            port: Some(3000),
        },
        skills: &["copywriting", "summarize-docs"],
        ..BASE
    },
    Stack {
        id: "docker-compose",
        name: "Docker Compose",
        group: StackGroup::Docs,
        summary: "Run services locally in containers",
        needs: &["docker"],
        starter: &[
            README,
            ("compose.yaml", "services:\n  web:\n    image: nginx:alpine\n    ports:\n      - \"8080:80\"\n    volumes:\n      - ./public:/usr/share/nginx/html:ro\n"),
            ("public/index.html", "<h1>{title}</h1>\n"),
        ],
        conventions: Conventions {
            install: None,
            dev: Some("docker compose up"),
            build: None,
            test: None,
            port: Some(8080),
        },
        skills: &["docker", "security-review", "secrets-management", "backups-and-restore"],
        ..BASE
    },
    Stack {
        id: "terraform",
        name: "Terraform",
        group: StackGroup::Docs,
        summary: "Infrastructure as code",
        needs: &["terraform"],
        starter: &[
            README,
            (".gitignore", ".terraform/\n*.tfstate\n*.tfstate.*\n.DS_Store\n"),
            ("main.tf", "terraform {\n  required_version = \">= 1.5\"\n}\n\n# Add providers and resources here. Credentials come from the environment, never from this file.\n"),
        ],
        conventions: Conventions {
            install: Some("terraform init"),
            dev: Some("terraform plan"),
            build: None,
            test: Some("terraform validate"),
            port: None,
        },
        notes: "Never run `terraform apply` without the user's explicit go-ahead.",
        skills: &["security-review", "ci-setup", "terraform-infra", "secrets-management"],
        ..BASE
    },
    Stack {
        id: "github-actions",
        name: "GitHub Actions",
        group: StackGroup::Docs,
        summary: "CI workflows for a repository",
        starter: &[
            README,
            (".github/workflows/ci.yml", "name: CI\non: [push, pull_request]\njobs:\n  check:\n    runs-on: ubuntu-latest\n    steps:\n      - uses: actions/checkout@v4\n      - run: echo \"Add build and test steps here\"\n"),
        ],
        skills: &["ci-setup", "security-review", "ci-failure-triage", "secrets-management"],
        ..BASE
    },
];

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_stack_has_a_unique_id_and_a_way_to_start() {
        let mut ids = HashSet::new();
        for s in catalog() {
            assert!(ids.insert(s.id), "duplicate id {}", s.id);
            assert!(
                s.id.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "{}",
                s.id
            );
            assert!(!s.name.is_empty() && !s.summary.is_empty(), "{}", s.id);
            assert!(
                s.scaffold.is_some() || !s.starter.is_empty(),
                "{} has neither a command nor a starter",
                s.id
            );
        }
        assert!(catalog().len() >= 75, "{} stacks", catalog().len());
        for g in StackGroup::ALL {
            assert!(catalog().iter().any(|s| s.group == g), "{g:?} is empty");
        }
    }

    #[test]
    fn starter_paths_stay_inside_the_project() {
        let vars = Vars::new("Coffee shop", "coffee-shop");
        for s in catalog() {
            let mut seen = HashSet::new();
            for (path, _) in s.starter {
                let path = vars.fill(path);
                assert!(seen.insert(path.clone()), "{} writes {path} twice", s.id);
                assert!(
                    !path.starts_with('/') && !path.contains('\\'),
                    "{}: {path}",
                    s.id
                );
                assert!(
                    path.split('/')
                        .all(|part| !part.is_empty() && part != ".." && part != "."),
                    "{}: {path}",
                    s.id
                );
                assert!(!path.starts_with(".git/"), "{}: {path}", s.id);
            }
        }
    }

    #[test]
    fn commands_are_fixed_programs_with_known_placeholders() {
        let known = ["{name}", "{pkg}", "{title}"];
        for s in catalog() {
            let Some(cmd) = s.scaffold else { continue };
            assert!(
                !s.needs.is_empty(),
                "{} runs {} without saying it needs it",
                s.id,
                cmd.program
            );
            assert!(
                cmd.program
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-'),
                "{}: program {}",
                s.id,
                cmd.program
            );
            for arg in cmd.args {
                // Never run through a shell, but keep arguments plain anyway.
                assert!(
                    !arg.contains(['|', ';', '&', '`', '$', '>', '<', '\n']),
                    "{}: {arg}",
                    s.id
                );
                let mut rest = *arg;
                while let Some(i) = rest.find('{') {
                    let end = rest[i..].find('}').map(|e| i + e + 1).unwrap_or(rest.len());
                    assert!(
                        known.contains(&&rest[i..end]),
                        "{}: unknown placeholder in {arg}",
                        s.id
                    );
                    rest = &rest[end..];
                }
            }
            if cmd.creates_dir {
                assert!(
                    cmd.args.contains(&"{name}"),
                    "{} must create {{name}}",
                    s.id
                );
            }
        }
    }

    #[test]
    fn starter_files_use_only_known_placeholders() {
        // Code in starters must not use `{name}` etc. for its own variables.
        let vars = Vars::new("Coffee shop", "coffee-shop");
        for s in catalog() {
            for (path, contents) in s.starter {
                let filled = vars.fill(contents);
                for token in ["{name}", "{pkg}", "{title}"] {
                    assert!(!filled.contains(token), "{} {path}", s.id);
                }
                assert!(
                    !filled.contains("${coffee"),
                    "{} {path}: a placeholder inside JS code",
                    s.id
                );
                assert!(
                    !filled.contains("{coffee"),
                    "{} {path}: a placeholder inside code",
                    s.id
                );
            }
        }
    }

    #[test]
    fn titles_are_cleaned_before_they_reach_files() {
        let v = Vars::new("Joe's \"Coffee\" <script>", "joes-coffee");
        assert_eq!(v.title, "Joes Coffee script");
        assert_eq!(v.pkg, "joes_coffee");
        assert_eq!(Vars::new("", "1st-app").pkg, "app_1st_app");
        assert_eq!(Vars::new("!!!", "x").title, "My project");
        let html = v.fill("<title>{title}</title>");
        assert_eq!(html, "<title>Joes Coffee script</title>");
    }

    #[test]
    fn agents_md_lists_the_stack_and_its_commands() {
        let next = find("nextjs").expect("nextjs");
        let md = agents_md("Bloom Atlas", Some(next), None);
        assert!(md.contains("# Bloom Atlas") && md.contains("Next.js"));
        assert!(md.contains("`npm run dev`") && md.contains("localhost:3000"));
        assert!(md.contains(".agents/skills/"));
        let other = agents_md("X", None, Some("SolidStart with Drizzle"));
        assert!(other.contains("SolidStart with Drizzle"));
        assert!(CLAUDE_MD.starts_with("@AGENTS.md"));
    }

    #[test]
    fn the_picker_shows_commands_and_missing_tool_names() {
        let info = find("nextjs").expect("nextjs").info();
        assert_eq!(info.needs_labels, vec!["Node.js"]);
        assert!(info
            .command
            .unwrap()
            .starts_with("npx --yes create-next-app@latest ."));
        let angular = find("angular").expect("angular").info();
        assert!(angular
            .command
            .expect("a command")
            .contains("new my-project"));
        assert!(find("static-site")
            .expect("static-site")
            .info()
            .command
            .is_none());
    }
}
