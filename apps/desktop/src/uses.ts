/** Ready-made starting points for a new chat ("what can I do?"). Each fills
 *  the console and presets a stack and team mode; nothing runs until START. */
export interface UseCase {
  title: string;
  prompt: string;
  stack?: string;
  team?: boolean;
}

export interface UseGroup {
  id: string;
  label: string;
  glyph: string;
  uses: UseCase[];
}

export const USE_GROUPS: UseGroup[] = [
  {
    id: "websites",
    label: "Websites",
    glyph: "◰",
    uses: [
      { title: "Landing page for my business", stack: "astro", prompt: "Build a landing page for my business: [what you do, who it's for]. Include a hero, benefits, how it works, testimonials placeholders, pricing and a contact form." },
      { title: "Personal portfolio", stack: "nextjs", prompt: "Build a personal portfolio site with an about section, project gallery with case studies, and a contact page. Clean, modern design." },
      { title: "3D product showcase", stack: "threejs-site", team: true, prompt: "Make a website that shows my product as an interactive 3D model with a still-image fallback, a features section and a call to action. Product: [describe it]." },
      { title: "Blog with articles", stack: "astro", prompt: "Set up a blog with a home page listing posts, tag pages, an RSS feed and three example articles about [topic]." },
      { title: "Restaurant or café site", stack: "static-site", prompt: "Build a site for a café called [name]: menu, opening hours, location map link, photo gallery placeholders and a reservation form." },
      { title: "Documentation site", stack: "docusaurus", prompt: "Create a documentation site for [project] with getting started, guides, an API reference outline and search." },
    ],
  },
  {
    id: "apps",
    label: "Apps",
    glyph: "▣",
    uses: [
      { title: "Expense tracker", stack: "react-vite", prompt: "Build an expense tracker: add expenses with category and date, monthly totals, a chart by category, and data saved in the browser." },
      { title: "To-do app with accounts", stack: "nextjs", team: true, prompt: "Build a to-do app with sign-in, lists, due dates and reminders. Use a database and keep it simple to deploy." },
      { title: "Habit tracker for iPhone", stack: "expo", prompt: "Make a habit tracker mobile app: daily habits, streaks, reminders and a calendar view." },
      { title: "Booking system", stack: "nextjs", team: true, prompt: "Build an appointment booking app for [business]: services, available time slots, booking form, confirmation page and an admin list of bookings." },
      { title: "Mac menu bar utility", stack: "swiftui-macos", prompt: "Make a small Mac menu bar app that [does something]. Keep it fast and native." },
      { title: "REST API for my app", stack: "fastapi", prompt: "Create a REST API for [domain] with CRUD endpoints, validation, a SQLite database, tests and automatic docs." },
    ],
  },
  {
    id: "games",
    label: "Games",
    glyph: "◆",
    uses: [
      { title: "2D platformer", stack: "phaser", prompt: "Make a 2D platformer with a running, jumping character, three levels, coins, enemies and a high-score table." },
      { title: "3D browser game", stack: "threejs-game", prompt: "Make a simple 3D game in the browser: [idea]. Keyboard and touch controls, a score and a restart screen." },
      { title: "Classic arcade remake idea", stack: "pygame", prompt: "Make an original arcade game inspired by the feel of 80s shooters (not a copy of any real game), with waves, power-ups and a score." },
      { title: "Word puzzle", stack: "react-vite", prompt: "Make a daily word puzzle game with a fresh puzzle each day, share-your-result text and a stats screen." },
    ],
  },
  {
    id: "data",
    label: "Data",
    glyph: "▤",
    uses: [
      { title: "Analyze my spreadsheet", stack: "pandas-analysis", prompt: "Analyze the spreadsheet I attached: clean it, summarize the key numbers, find trends and make charts. Put the results in a short report." },
      { title: "Sales dashboard", stack: "streamlit", prompt: "Build a dashboard from the attached sales data: totals, trends by month, top products and filters by region." },
      { title: "Budget planner", stack: "pandas-analysis", prompt: "Turn my income and expenses (attached) into a monthly budget with categories, a forecast for the next 6 months and a chart." },
      { title: "Clean up messy data", stack: "pandas-analysis", prompt: "Clean the attached CSV files: fix headers, dates and duplicates, and save clean copies with a log of every change." },
    ],
  },
  {
    id: "writing",
    label: "Writing",
    glyph: "✎",
    uses: [
      { title: "Turn notes into a report", stack: "notes-docs", prompt: "Turn the notes I attached into a well-structured report with an executive summary, sections and recommendations." },
      { title: "Write a pitch deck outline", stack: "notes-docs", prompt: "Write a 10–12 slide pitch deck outline with speaker notes for [startup idea]." },
      { title: "Newsletter issue", stack: "notes-docs", prompt: "Write this month's newsletter about [topics] with a catchy subject line, three sections and a call to action." },
      { title: "Résumé and cover letter", stack: "notes-docs", prompt: "Improve my résumé (attached) for a [role] job and write a matching cover letter." },
      { title: "Translate my documents", stack: "notes-docs", prompt: "Translate the attached documents into [language], keeping formatting and terminology consistent." },
    ],
  },
  {
    id: "research",
    label: "Research",
    glyph: "⌕",
    uses: [
      { title: "Research a topic with sources", stack: "notes-docs", prompt: "Research [topic] and write a sourced summary: key facts, different viewpoints, and a list of sources with links." },
      { title: "Compare competitors", stack: "notes-docs", team: true, prompt: "Compare the main competitors for [product]: features, pricing, strengths, weaknesses, and where the opportunity is." },
      { title: "Literature review", stack: "notes-docs", prompt: "Do a short literature review on [question]: the main studies, what they found, and gaps, with citations." },
    ],
  },
  {
    id: "files",
    label: "Files",
    glyph: "⎘",
    uses: [
      { title: "Organize my Downloads", stack: "python-automation", prompt: "Look at the folder I attached and propose a tidy structure by type and date. Move nothing yet: write the plan and a script that does it with a log." },
      { title: "Rename photos by date", stack: "python-automation", prompt: "Write a script that renames the photos I attached to YYYY-MM-DD names from their capture date, without overwriting anything." },
      { title: "Summarize a folder of PDFs", stack: "notes-docs", prompt: "Summarize each PDF I attached in five bullet points, then write one overview comparing them." },
    ],
  },
  {
    id: "automations",
    label: "Automations",
    glyph: "↻",
    uses: [
      { title: "Discord bot", stack: "discord-bot", prompt: "Make a Discord bot with slash commands for [purpose], a help command and friendly error messages." },
      { title: "Chrome extension", stack: "chrome-extension", prompt: "Make a Chrome extension that [does something] with a small popup and minimal permissions." },
      { title: "Command-line tool", stack: "node-cli", prompt: "Make a command-line tool that [does something], with --help, clear errors and tests." },
      { title: "Website change checker", stack: "python-automation", prompt: "Write a script that checks a web page I choose for changes and writes what changed to a log file." },
    ],
  },
];
