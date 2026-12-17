use super::*;

#[test]
fn requests_addressed_to_an_agent_are_recognized() {
    assert_eq!(addressed_agent("Codex, organize these"), Some(CODEX));
    assert_eq!(addressed_agent("claude: summarize"), Some(CLAUDE));
    assert_eq!(addressed_agent("@Claude, summarize"), Some(CLAUDE));
    assert_eq!(addressed_agent("Claude Shannon's papers: summarize"), None);
    assert_eq!(addressed_agent("Summarize the reports"), None);
}

#[test]
fn normalized_paths_cant_climb_out_through_missing_folders() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().canonicalize().unwrap();
    assert_eq!(
        normalize(&dir.path().join("new/sub/x.txt")),
        real.join("new/sub/x.txt")
    );
    assert_eq!(
        normalize(&dir.path().join("new/../../escape.txt")),
        PathBuf::from("/nonexistent-invalid-path")
    );
}

fn step(id: &str, key: &str, state: &str, deps: &[&str]) -> DeskTask {
    DeskTask {
        id: id.into(),
        request: "r".into(),
        agent: CODEX.into(),
        state: state.into(),
        grant_ids: vec![],
        staging: None,
        result: None,
        detail: None,
        created_at: 0,
        updated_at: 0,
        seat_id: None,
        role_id: None,
        team_id: Some("team".into()),
        depends_on: deps.iter().map(|d| (*d).to_owned()).collect(),
        plan_key: Some(key.into()),
    }
}

/// LIVE: a real team run with the installed Codex and Claude Code (uses a
/// little of both plans). Run deliberately:
/// `cargo test live_team -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "live: runs a small team with the installed Codex and Claude Code"]
async fn live_team_runs_independent_steps_together_and_passes_results_on() {
    use continuum_core::{Clock, SystemClock};
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let root = tempfile::Builder::new()
        .prefix(".continuum-live-team-")
        .tempdir_in(&home)
        .unwrap();
    let shared = root.path().join("notes");
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::write(
        shared.join("notes.txt"),
        "Shopping notes: apples and bananas from the market, carrots and spinach from the farm.\n",
    )
    .unwrap();
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let store = Arc::new(Store::open(&root.path().join("db.sqlite"), clock.clone()).unwrap());
    let grant = store
        .add_grant(
            &shared.canonicalize().unwrap(),
            GrantKind::Folder,
            Access {
                read: true,
                send: true,
                modify: false,
            },
        )
        .unwrap();
    let desk = Arc::new(DeskManager::new(
        Arc::new(|_: &str| {}),
        store.clone(),
        &root.path().join("data"),
        Arc::new(CodexAdapter::new(clock.clone())),
        Arc::new(ClaudeCodeAdapter::new(clock.clone())),
    ));
    let seats = store.seats().unwrap();
    let codex = seats.iter().find(|s| s.agent == CODEX).unwrap().clone();
    let claude = seats.iter().find(|s| s.agent == CLAUDE).unwrap().clone();
    let request = format!(
        "Plan exactly three steps. Step `fruits` for seat {codex_id}: write fruits.md listing every fruit in notes.txt. \
         Step `vegetables` for seat {claude_id}: write vegetables.md listing every vegetable in notes.txt. \
         Step `index` for seat {codex_id}, after both: write index.md with a Fruits and a Vegetables heading, using the files the other two steps produced. \
         The final step is `index`.",
        codex_id = codex.id,
        claude_id = claude.id
    );
    let team = desk
        .start_team(&request, &codex.id, &[grant.id], None)
        .unwrap();
    let started = std::time::Instant::now();
    let team = loop {
        let t = store.team_run(&team.id).unwrap();
        if continuum_storage::TERMINAL_TEAM_STATES.contains(&t.state.as_str()) {
            break t;
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(900),
            "team took too long"
        );
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    };
    let steps = store.team_steps(&team.id).unwrap();
    for st in &steps {
        println!(
            "{:<10} {:<10} {:<12} deps={:?} detail={:?}",
            st.plan_key.clone().unwrap_or_default(),
            st.agent,
            st.state,
            st.depends_on,
            st.detail
        );
    }
    println!(
        "team: {} {:?} after {:?}",
        team.state,
        team.detail,
        started.elapsed()
    );
    assert_eq!(team.state, "completed", "{:?}", team.detail);
    let work: Vec<&DeskTask> = steps
        .iter()
        .filter(|s| s.plan_key.as_deref() != Some(PLAN_KEY))
        .collect();
    assert_eq!(work.len(), 3);
    let at = |task: &DeskTask, kind: &str| {
        store
            .desk_events(&task.id)
            .unwrap()
            .into_iter()
            .find(|e| e.kind == kind)
            .map(|e| e.at)
            .unwrap()
    };
    let (finals, independent): (Vec<&DeskTask>, Vec<&DeskTask>) =
        work.iter().partition(|s| s.depends_on.len() == 2);
    assert_eq!(finals.len(), 1, "one step combines the other two");
    assert_eq!(independent.len(), 2);
    let (a, b) = (independent[0], independent[1]);
    assert_ne!(a.agent, b.agent, "the two lists go to Codex and Claude");
    // Parallel: each independent step started before the other finished.
    assert!(
        at(a, "started") < at(b, "finished") && at(b, "started") < at(a, "finished"),
        "independent steps overlapped"
    );
    // Ordering: the combining step started after both finished.
    let f = finals[0];
    assert!(at(f, "started") >= at(a, "finished") && at(f, "started") >= at(b, "finished"));
    // Handoff: the final file uses both teammates' results.
    let index = std::fs::read_to_string(f.staging.as_ref().unwrap().join("index.md"))
        .unwrap()
        .to_lowercase();
    println!("index.md:\n{index}");
    for word in ["apple", "banana", "carrot", "spinach"] {
        assert!(index.contains(word), "index.md is missing {word}");
    }
}

// ------------------------------------------------ folders and projects

/// A desk with a synthetic store, one shared folder and two screens;
/// nothing here starts an agent.
struct TestDesk {
    _root: tempfile::TempDir,
    shared: PathBuf,
    store: Arc<Store>,
    desk: Arc<DeskManager>,
    grant: i64,
}

fn test_desk(modify: bool) -> TestDesk {
    use continuum_core::{Clock, SystemClock};
    // Project folders must be under the home folder, like real ones.
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let root = tempfile::Builder::new()
        .prefix(".continuum-test-folders-")
        .tempdir_in(&home)
        .unwrap();
    let shared = root.path().join("shared");
    std::fs::create_dir_all(&shared).unwrap();
    let shared = shared.canonicalize().unwrap();
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let store = Arc::new(Store::open(&root.path().join("db.sqlite"), clock.clone()).unwrap());
    let grant = store
        .add_grant(
            &shared,
            GrantKind::Folder,
            Access {
                read: true,
                send: true,
                modify,
            },
        )
        .unwrap();
    let desk = Arc::new(DeskManager::new(
        Arc::new(|_: &str| {}),
        store.clone(),
        &root.path().join("data"),
        Arc::new(CodexAdapter::new(clock.clone())),
        Arc::new(ClaudeCodeAdapter::new(clock.clone())),
    ));
    TestDesk {
        _root: root,
        shared,
        store,
        desk,
        grant: grant.id,
    }
}

impl TestDesk {
    fn team(&self) -> (TeamRun, DeskTask) {
        let seat = self.store.seats().unwrap()[0].clone();
        let team = self
            .store
            .create_team_run("make me an amzing website on coffee", Some(&seat.id))
            .unwrap();
        let planner = self
            .store
            .create_team_step(
                &team.id,
                &NewStep {
                    request: "make me an amzing website on coffee",
                    agent: &seat.agent,
                    seat_id: Some(&seat.id),
                    role_id: None,
                    grant_ids: &[self.grant],
                    depends_on: &[],
                    plan_key: PLAN_KEY,
                    state: "completed",
                },
            )
            .unwrap();
        (team, planner)
    }

    fn step(&self, team: &str, key: &str) -> DeskTask {
        let seat = self.store.seats().unwrap()[0].clone();
        self.store
            .create_team_step(
                team,
                &NewStep {
                    request: key,
                    agent: &seat.agent,
                    seat_id: Some(&seat.id),
                    role_id: None,
                    grant_ids: &[self.grant],
                    depends_on: &[],
                    plan_key: key,
                    state: "running",
                },
            )
            .unwrap()
    }

    /// The step's working folder, as an agent would leave it.
    fn out(&self, task: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let out = self.desk.task_dir(task).join("out");
        for (name, bytes) in files {
            let path = out.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        out
    }
}

#[test]
fn what_agents_ask_to_remember_comes_back_in_later_prompts() {
    let td = test_desk(false);
    let (_team, planner) = td.team();
    let message = "Built the menu page.\n\nREMEMBER:\n- preference: The user likes warm brown colours and no stock photos\n- decision: The menu data lives in data/menu.json";
    td.desk
        .learn(&planner.id, message, Some("proj_x"), "codex · Codex");
    // In the project: both notes; elsewhere only the preference.
    let here = td
        .desk
        .memory_section(
            "codex",
            "make the menu page warmer",
            Some("proj_x"),
            None,
            "t1",
        )
        .text;
    assert!(
        here.contains("preference: The user likes warm brown colours"),
        "{here}"
    );
    assert!(
        here.contains("decision: The menu data lives in data/menu.json"),
        "{here}"
    );
    assert!(
        here.contains("REMEMBER:"),
        "every prompt says how to add notes"
    );
    let elsewhere = td
        .desk
        .memory_section(
            "codex",
            "warm brown colours for a poem",
            None,
            Some("low"),
            "t2",
        )
        .text;
    assert!(elsewhere.contains("warm brown"));
    assert!(
        !elsewhere.contains("menu.json"),
        "project notes stay in their project"
    );
    // The task records what was learned; learning it again merges.
    let events = td.store.desk_events(&planner.id).unwrap();
    assert!(events.iter().any(|e| e.kind == "remembered"));
    td.desk
        .learn(&planner.id, message, Some("proj_x"), "claude-code · Claude");
    let all = td
        .store
        .memories(continuum_storage::MemoryQuery::default())
        .unwrap();
    assert_eq!(all.len(), 2);
    assert!(all.iter().all(|m| m.seen == 2));
}

#[test]
fn the_token_minimizer_learns_from_each_finished_run() {
    let td = test_desk(false);
    let (_team, step) = td.team();
    td.store
        .remember(
            "global",
            "decision",
            "Prices are shown in euros with two decimals",
            "you",
        )
        .unwrap();
    let section = td
        .desk
        .memory_section("codex", "show the prices", None, None, &step.id);
    assert_eq!(section.chosen.len(), 1);
    let prompt = format!("Do the work.\n\n{}", section.text);
    td.desk.pending.lock().unwrap().insert(
        step.id.clone(),
        PendingRun {
            agent: "codex".into(),
            prompt,
            request: "show the prices".into(),
            considered: section.considered,
            chosen: section.chosen,
        },
    );
    td.store
        .append_desk_event(
            &step.id,
            "finished",
            &json!({ "usage": { "input_tokens": 12000, "cached_input_tokens": 9000, "output_tokens": 300 } }),
        )
        .unwrap();
    let out = td.out(&step.id, &[]);
    td.desk.train(
        &step.id,
        "Prices now show in euros with two decimals.",
        &out,
    );
    let model = td.desk.token_model();
    assert_eq!(
        model.estimator("codex").samples,
        1,
        "learned the prompt's real cost"
    );
    assert_eq!(model.utility.samples, 1);
    assert_eq!(model.utility.positives, 1, "the note was used");
    // Saved, so it survives a restart.
    assert_eq!(td.store.token_model().utility.samples, 1);
    assert!(td.desk.pending.lock().unwrap().is_empty());
}

#[test]
fn names_from_agents_cant_name_a_path() {
    assert_eq!(safe_name("Bloom Atlas!", "x"), "bloom-atlas");
    assert_eq!(safe_name("../../etc/passwd", "x"), "etc-passwd");
    assert_eq!(safe_name("  /  ", "fallback"), "fallback");
    assert_eq!(safe_name(&"a".repeat(100), "x").len(), 40);
    assert_eq!(
        name_from_request("make me an amzing website on coffee, 3d assets and everything"),
        "Website coffee 3d"
    );
    assert_eq!(name_from_request("make it amazing"), "Team project");
}

#[test]
fn a_saved_folder_keeps_its_files_and_leaves_out_links_and_repos() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("site");
    std::fs::create_dir_all(from.join("js")).unwrap();
    std::fs::create_dir_all(from.join(".git")).unwrap();
    std::fs::write(from.join("index.html"), "<h1>Coffee</h1>").unwrap();
    std::fs::write(from.join("js/app.js"), "console.log(1)").unwrap();
    std::fs::write(from.join(".git/config"), "x").unwrap();
    std::fs::write(dir.path().join("secret.txt"), "secret").unwrap();
    std::os::unix::fs::symlink(dir.path().join("secret.txt"), from.join("leak.txt")).unwrap();
    std::fs::hard_link(dir.path().join("secret.txt"), from.join("linked.txt")).unwrap();
    let dest = dir.path().join("saved");
    let (files, skipped) = copy_tree(&from, &dest).unwrap();
    assert_eq!(
        (files, skipped),
        (2, 2),
        "two files; the link and the hard link left out"
    );
    assert_eq!(
        std::fs::read_to_string(dest.join("js/app.js")).unwrap(),
        "console.log(1)"
    );
    assert!(!dest.join("leak.txt").exists() && !dest.join("linked.txt").exists());
    assert!(!dest.join(".git").exists());
    assert_eq!(count_files(&from), 2);
}

#[test]
fn a_saved_folder_is_never_written_through_a_link_at_the_destination() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("site");
    std::fs::create_dir_all(from.join("js")).unwrap();
    std::fs::write(from.join("js/app.js"), "x").unwrap();
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let dest = dir.path().join("saved");
    std::fs::create_dir_all(&dest).unwrap();
    std::os::unix::fs::symlink(&elsewhere, dest.join("js")).unwrap();
    assert!(copy_tree(&from, &dest).unwrap_err().contains("is a link"));
    assert!(!elsewhere.join("app.js").exists());
}

#[test]
fn a_team_run_becomes_a_project_holding_every_steps_work() {
    let t = test_desk(true);
    let (team, planner) = t.team();
    let (id, root, name) = t
        .desk
        .create_team_project(&planner, Some("Bloom Atlas!"))
        .unwrap();
    assert_eq!(name, "Bloom Atlas!");
    assert_eq!(root, t.shared.join("bloom-atlas"));
    assert!(t.store.list_projects().unwrap().iter().any(|p| p.id == id));
    // A second run with the same name gets its own folder.
    let (_, again, _) = t
        .desk
        .create_team_project(&planner, Some("Bloom Atlas"))
        .unwrap();
    assert_eq!(again, t.shared.join("bloom-atlas-2"));

    let plan = json!({
        "final_step": "website",
        "project": { "id": id.as_str(), "root": root, "name": name },
    });
    t.store
        .set_team_state(&team.id, "running", None, Some(&plan), false)
        .unwrap();
    let assets = t.step(&team.id, "assets");
    let website = t.step(&team.id, "website");

    let out = t.out(
        &assets.id,
        &[
            ("models/cup.glb", &[0u8, 159, 146, 150]),
            ("licenses.md", b"CC0"),
        ],
    );
    let save_to = t.desk.team_save_to(&assets);
    t.desk
        .collect_outputs_with(&assets.id, &out, save_to, false)
        .unwrap();
    let part = root.join(TEAM_WORK_DIR).join("assets");
    assert_eq!(
        std::fs::read(part.join("models/cup.glb")).unwrap(),
        [0u8, 159, 146, 150]
    );
    assert!(part.join("licenses.md").exists());

    let out = t.out(
        &website.id,
        &[
            ("site/index.html", b"<h1>Bloom Atlas</h1>"),
            ("site/js/app.js", b"x"),
            ("README.md", b"Open site/index.html"),
            (NOTES_FILE, b"notes for the next step"),
        ],
    );
    let save_to = t.desk.team_save_to(&website);
    t.desk
        .collect_outputs_with(&website.id, &out, save_to, false)
        .unwrap();
    assert!(root.join("site/index.html").exists() && root.join("site/js/app.js").exists());
    assert!(root.join("README.md").exists());
    assert!(
        !root.join(NOTES_FILE).exists(),
        "Continuum's own notes stay behind"
    );
    let actions = t.store.desk_actions(&website.id).unwrap();
    let folder = actions
        .iter()
        .find(|a| a.payload["name"] == "site")
        .unwrap();
    assert_eq!(folder.state, "applied");
    assert_eq!(folder.payload["files"], 2);
    assert!(folder.outcome.as_deref().unwrap().ends_with("(2 files)"));

    t.desk.finish_team_project(&team.id, true);
    let memory = t.store.memory(&id).unwrap();
    assert!(memory.iter().any(|m| m.title == "Built by the team"));
    assert!(t.store.project_snapshot(&id).unwrap().is_some());
}

#[test]
fn without_a_folder_that_allows_changes_there_is_no_project() {
    let t = test_desk(false);
    let (team, planner) = t.team();
    let err = t.desk.create_team_project(&planner, None).unwrap_err();
    assert!(err.contains("permission to change files"), "{err}");
    assert!(t.store.list_projects().unwrap().is_empty());
    // Without a project the final step saves as a solo task does, and
    // other steps only pass their work on.
    t.store
        .set_team_state(
            &team.id,
            "running",
            None,
            Some(&json!({ "final_step": "website" })),
            false,
        )
        .unwrap();
    let assets = t.step(&team.id, "assets");
    let website = t.step(&team.id, "website");
    assert!(matches!(t.desk.team_save_to(&assets), SaveTo::Nowhere));
    assert!(matches!(
        t.desk.team_save_to(&website),
        SaveTo::SharedFolder
    ));
}

/// A throwaway desk for live tests: its own database and data folder
/// in a temporary folder under the home folder, one shared folder with
/// coffee notes, and the given screens (replacing the default two).
struct LiveDesk {
    _root: tempfile::TempDir,
    store: Arc<Store>,
    desk: Arc<DeskManager>,
    grant: i64,
}

fn live_desk(seats: &[(&str, &str, Option<&str>)]) -> LiveDesk {
    use continuum_core::{Clock, SystemClock};
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let root = tempfile::Builder::new()
        .prefix(".continuum-live-orchestrator-")
        .tempdir_in(&home)
        .unwrap();
    let shared = root.path().join("coffee");
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::write(
        shared.join("notes.txt"),
        "Coffee notes:\n- Coffee beans are the seeds of a cherry-like fruit.\n- Espresso was invented in Italy around 1900.\n- Finland drinks the most coffee per person.\n",
    )
    .unwrap();
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let store = Arc::new(Store::open(&root.path().join("db.sqlite"), clock.clone()).unwrap());
    let grant = store
        .add_grant(
            &shared.canonicalize().unwrap(),
            GrantKind::Folder,
            Access {
                read: true,
                send: true,
                modify: false,
            },
        )
        .unwrap();
    for s in store.seats().unwrap() {
        store.remove_seat(&s.id).unwrap();
    }
    for (label, agent, role) in seats {
        store.add_seat(label, agent, *role).unwrap();
    }
    let desk = Arc::new(DeskManager::new(
        Arc::new(|_: &str| {}),
        store.clone(),
        &root.path().join("data"),
        Arc::new(CodexAdapter::new(clock.clone())),
        Arc::new(ClaudeCodeAdapter::new(clock.clone())),
    ));
    LiveDesk {
        _root: root,
        store,
        desk,
        grant: grant.id,
    }
}

impl LiveDesk {
    fn seat(&self, label: &str) -> Seat {
        self.store
            .seats()
            .unwrap()
            .into_iter()
            .find(|s| s.label == label)
            .unwrap()
    }

    /// Submits like the console does: a routing task on one screen.
    fn submit(&self, request: &str, seat: &Seat) -> String {
        let t = self
            .store
            .create_desk_task(request, &seat.agent, "routing", &[self.grant], None)
            .unwrap();
        self.store
            .set_desk_assignment(&t.id, Some(&seat.id), seat.role_id.as_deref())
            .unwrap();
        self.desk.route_new(t.id.clone());
        t.id
    }

    async fn wait_for(&self, id: &str, states: &[&str]) -> DeskTask {
        let started = std::time::Instant::now();
        loop {
            let t = self.store.desk_task(id).unwrap();
            if states.contains(&t.state.as_str()) {
                return t;
            }
            assert!(
                started.elapsed() < std::time::Duration::from_secs(600),
                "stuck in {}: {:?}",
                t.state,
                t.detail
            );
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
    }

    fn events(&self, id: &str) -> Vec<(String, serde_json::Value)> {
        self.store
            .desk_events(id)
            .unwrap()
            .into_iter()
            .map(|e| (e.kind, e.payload))
            .collect()
    }
}

/// LIVE, no model call: what the orchestrator learns about each agent
/// (install, version, sign-in, and each CLI's own usage report).
/// `cargo test live_orchestrator_health -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "live: asks the installed CLIs for their status and usage"]
async fn live_orchestrator_health_reads_both_agents() {
    let d = live_desk(&[("Codex", CODEX, None), ("Claude", CLAUDE, None)]);
    for agent in [CODEX, CLAUDE] {
        let usage = d.desk.usage_block(agent).await;
        let why = d.desk.unavailable(agent).await;
        println!(
            "{agent}: can take work: {} {:?} (usage: {:?})",
            why.is_none(),
            why,
            usage
        );
        let readings = if agent == CLAUDE {
            d.desk.claude.read_usage().await
        } else {
            d.desk.codex.read_usage().await
        };
        for r in readings.unwrap_or_default() {
            println!("  {} {:?}% used", r.window, r.used_percent);
        }
    }
    assert_eq!(d.desk.blocker(CODEX).await, None, "Codex can run");
}

/// LIVE (Codex only): a request sent to the wrong screen is offered to
/// the right one on screen; accepted, it runs there.
/// `cargo test live_handoff_from -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "live: runs Codex once"]
async fn live_handoff_from_a_mismatched_screen_runs_where_it_fits() {
    let d = live_desk(&[
        ("Codex", CODEX, Some("builtin:file-organizer")),
        ("Codex 2", CODEX, Some("builtin:frontend-developer")),
    ]);
    let (organizer, front) = (d.seat("Codex"), d.seat("Codex 2"));
    let id = d.submit(
        "Build index.html: a small responsive web page with inline CSS that lists the three coffee facts from notes.txt.",
        &organizer,
    );
    let t = d
        .wait_for(
            &id,
            &["handoff", "queued", "running", "completed", "failed"],
        )
        .await;
    assert_eq!(
        t.state, "handoff",
        "the orchestrator asks first: {:?}",
        t.detail
    );
    let offer = d
        .events(&id)
        .into_iter()
        .rev()
        .find(|(k, _)| k == "handoff")
        .unwrap()
        .1;
    println!("offer: {offer}");
    assert_eq!(offer["to_seat"], front.id.as_str());
    assert_eq!(offer["origin"], "orchestrator");
    println!("{}", d.desk.decide_handoff(&id, "accept").unwrap());
    let done = d
        .wait_for(&id, &["completed", "failed", "waiting_agent", "cancelled"])
        .await;
    assert_eq!(done.state, "completed", "{:?}", done.detail);
    assert_eq!(
        done.seat_id.as_deref(),
        Some(front.id.as_str()),
        "ran on the frontend screen"
    );
    assert_eq!(done.role_id.as_deref(), Some("builtin:frontend-developer"));
    let page = std::fs::read_to_string(done.staging.unwrap().join("index.html"))
        .unwrap()
        .to_lowercase();
    assert!(
        page.contains("espresso") && page.contains("finland"),
        "{page}"
    );
}

/// LIVE (Codex only): an agent finishes its own part and asks the
/// orchestrator to pass the rest to the screen whose role fits; the
/// user accepts and the next screen builds on its results.
/// `cargo test live_agent_asks -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "live: runs Codex twice"]
async fn live_agent_asks_to_hand_on_work_that_isnt_its_role() {
    let d = live_desk(&[
        ("Codex", CODEX, Some("builtin:researcher")),
        ("Codex 2", CODEX, Some("builtin:frontend-developer")),
    ]);
    let (research, front) = (d.seat("Codex"), d.seat("Codex 2"));
    let id = d.submit(
        "Pull the three coffee facts out of notes.txt into facts.md. Then a one-page website, index.html with inline CSS, should present those facts.",
        &research,
    );
    let mut first = d
        .wait_for(&id, &["completed", "failed", "handoff", "waiting_agent"])
        .await;
    if first.state == "handoff" {
        // Mostly website work, so the orchestrator suggests the frontend
        // screen first; the user keeps it with the researcher.
        println!("orchestrator first suggested: {:?}", first.detail);
        d.desk.decide_handoff(&id, "keep").unwrap();
        first = d
            .wait_for(&id, &["completed", "failed", "waiting_agent"])
            .await;
    }
    assert_eq!(
        first.state,
        "completed",
        "{:?} {:?}",
        first.detail,
        d.events(&id)
    );
    println!("researcher said: {:?}", first.result);
    let staged = first.staging.clone().unwrap();
    assert!(
        staged.join("facts.md").exists(),
        "the researcher did its own part"
    );
    let asked = d
        .store
        .desk_tasks()
        .unwrap()
        .into_iter()
        .find(|t| t.depends_on == vec![id.clone()])
        .expect("the researcher asked to hand the website on");
    assert_eq!(asked.state, "handoff");
    assert_eq!(asked.seat_id.as_deref(), Some(front.id.as_str()));
    let offer = d
        .events(&asked.id)
        .into_iter()
        .find(|(k, _)| k == "handoff")
        .unwrap()
        .1;
    println!("offer: {offer}\ntask: {}", asked.request);
    assert_eq!(offer["origin"], "agent");
    d.desk.decide_handoff(&asked.id, "accept").unwrap();
    let done = d
        .wait_for(
            &asked.id,
            &["completed", "failed", "waiting_agent", "cancelled"],
        )
        .await;
    assert_eq!(done.state, "completed", "{:?}", done.detail);
    let page = std::fs::read_to_string(done.staging.unwrap().join("index.html"))
        .unwrap()
        .to_lowercase();
    assert!(
        page.contains("espresso") && page.contains("finland"),
        "built from the facts: {page}"
    );
}

/// LIVE (Codex only): a team run with a folder that allows changes
/// becomes a project there. The final step's folders (not just its top
/// files) are saved as the result and every other step's work sits in
/// team-work/. `cargo test live_team_run_becomes -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "live: runs a small Codex team"]
async fn live_team_run_becomes_a_project_with_its_folders() {
    let d = live_desk(&[
        ("Codex", CODEX, Some("builtin:project-coordinator")),
        ("Codex 2", CODEX, Some("builtin:ux-writer")),
        ("Codex 3", CODEX, Some("builtin:frontend-developer")),
    ]);
    d.desk.set_health(
        CLAUDE,
        Some("kept out of this test so no Claude usage is spent.".into()),
        Duration::from_secs(3600),
    );
    let target = d._root.path().join("my-websites");
    std::fs::create_dir_all(&target).unwrap();
    let changeable = d
        .store
        .add_grant(
            &target.canonicalize().unwrap(),
            GrantKind::Folder,
            Access {
                read: true,
                send: true,
                modify: true,
            },
        )
        .unwrap();
    let request = "As a team, make a tiny two-page tea website. One member writes copy.md with a title, \
                   a tagline and three short tea facts. Then one member builds the site in a site/ folder: \
                   site/index.html and site/about.html sharing site/css/style.css, using that copy. \
                   Name the project Tea Notes.";
    let coordinator = d.seat("Codex");
    let team = d
        .desk
        .start_team(request, &coordinator.id, &[d.grant, changeable.id], None)
        .unwrap();
    let started = std::time::Instant::now();
    let team = loop {
        let t = d.store.team_run(&team.id).unwrap();
        if continuum_storage::TERMINAL_TEAM_STATES.contains(&t.state.as_str()) {
            break t;
        }
        assert!(
            started.elapsed() < Duration::from_secs(900),
            "team took too long"
        );
        tokio::time::sleep(Duration::from_secs(2)).await;
    };
    let steps = d.store.team_steps(&team.id).unwrap();
    let planner = steps
        .iter()
        .find(|s| s.plan_key.as_deref() == Some(PLAN_KEY))
        .unwrap();
    let project = d
        .events(&planner.id)
        .into_iter()
        .find(|(k, _)| k == "project" || k == "project_skipped")
        .expect("the run made a project or said why not");
    println!("{}: {}", project.0, project.1);
    for st in &steps {
        println!(
            "{:<10} {:<10} {:?}",
            st.plan_key.clone().unwrap_or_default(),
            st.state,
            st.detail
        );
        for a in d.store.desk_actions(&st.id).unwrap() {
            println!(
                "    save {} -> {}: {}",
                a.payload["name"],
                a.state,
                a.outcome.unwrap_or_default()
            );
        }
    }
    println!("team: {} after {:?}", team.state, started.elapsed());
    assert_eq!(team.state, "completed", "{:?}", team.detail);
    assert_eq!(project.0, "project");
    let root = PathBuf::from(project.1["root"].as_str().unwrap());
    assert!(root.starts_with(target.canonicalize().unwrap()));
    let listing: Vec<String> = walk(&root);
    println!("project folder:\n  {}", listing.join("\n  "));
    assert!(
        root.join("site/index.html").is_file(),
        "the final step's folder was saved"
    );
    assert!(root.join("site/css/style.css").is_file());
    assert!(
        listing
            .iter()
            .any(|f| f.starts_with(&format!("{TEAM_WORK_DIR}/"))),
        "other steps' work kept"
    );
    let id = ProjectId::new(project.1["id"].as_str().unwrap());
    assert!(d.store.list_projects().unwrap().iter().any(|p| p.id == id));
    assert!(d
        .store
        .memory(&id)
        .unwrap()
        .iter()
        .any(|m| m.title == "Built by the team"));
}

/// LIVE (Codex only): a team run started inside a project (as a chat's
/// TEAM message does) works on that project and saves its result there,
/// with no shared folder needed. `cargo test live_team_inside -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "live: runs a small Codex team"]
async fn live_team_inside_a_project_saves_into_it() {
    let d = live_desk(&[
        ("Codex", CODEX, Some("builtin:project-coordinator")),
        ("Codex 2", CODEX, Some("builtin:ux-writer")),
        ("Codex 3", CODEX, Some("builtin:frontend-developer")),
    ]);
    d.desk.set_health(
        CLAUDE,
        Some("kept out of this test so no Claude usage is spent.".into()),
        Duration::from_secs(3600),
    );
    let root = d._root.path().join("Continuum Projects/tea-notes");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("AGENTS.md"), "# Tea notes\n").unwrap();
    let root = root.canonicalize().unwrap();
    let id = d.store.create_named_project(&root, "Tea notes").unwrap();
    let project = TeamProject::of(&d.store.project(&id).unwrap());
    let request = "As a team, make a tiny two-page tea website in this project. One member writes copy.md \
                   with a title, a tagline and three short tea facts. Then one member builds site/index.html \
                   and site/about.html sharing site/css/style.css, using that copy.";
    let coordinator = d.seat("Codex");
    let team = d
        .desk
        .start_team(request, &coordinator.id, &[], Some(&project))
        .unwrap();
    let started = std::time::Instant::now();
    let team = loop {
        let t = d.store.team_run(&team.id).unwrap();
        if continuum_storage::TERMINAL_TEAM_STATES.contains(&t.state.as_str()) {
            break t;
        }
        assert!(
            started.elapsed() < Duration::from_secs(900),
            "team took too long"
        );
        tokio::time::sleep(Duration::from_secs(2)).await;
    };
    for st in d.store.team_steps(&team.id).unwrap() {
        println!(
            "{:<12} {:<10} {:?}",
            st.plan_key.clone().unwrap_or_default(),
            st.state,
            st.detail
        );
        for a in d.store.desk_actions(&st.id).unwrap() {
            println!(
                "    save {} -> {}: {}",
                a.payload["name"],
                a.state,
                a.outcome.unwrap_or_default()
            );
        }
    }
    let listing = walk(&root);
    println!(
        "team: {} after {:?}\nproject folder:\n  {}",
        team.state,
        started.elapsed(),
        listing.join("\n  ")
    );
    assert_eq!(team.state, "completed", "{:?}", team.detail);
    let plan = team.plan.clone().unwrap();
    assert_eq!(
        plan["project"]["id"],
        id.as_str(),
        "the run kept the project it started in"
    );
    assert!(
        root.join("site/index.html").is_file(),
        "the result is in the project"
    );
    assert!(listing
        .iter()
        .any(|f| f.starts_with(&format!("{TEAM_WORK_DIR}/"))));
    assert!(d
        .store
        .active_grants()
        .unwrap()
        .iter()
        .any(|g| g.path == root && g.allows(Need::Modify)));
}

/// Every file under `root`, relative and sorted.
fn walk(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).unwrap().filter_map(Result::ok) {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push(p.strip_prefix(root).unwrap().to_string_lossy().into_owned());
            }
        }
    }
    out.sort();
    out
}

/// LIVE (Codex only; Claude is marked unavailable so none of its plan
/// usage is spent): the orchestrator picks the coordinator, checks the
/// plan, keeps work off the agent that can't run, and the steps run in
/// parallel on several screens before one combines them.
/// `cargo test live_orchestrated_team -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
#[ignore = "live: runs a small Codex team"]
async fn live_orchestrated_team_spreads_work_and_avoids_an_unavailable_agent() {
    let d = live_desk(&[
        ("Codex", CODEX, Some("builtin:ui-designer")),
        ("Claude", CLAUDE, Some("builtin:frontend-developer")),
        ("Codex 2", CODEX, Some("builtin:researcher")),
        ("Codex 3", CODEX, Some("builtin:project-coordinator")),
        ("Codex 4", CODEX, Some("builtin:ux-writer")),
        ("Codex 5", CODEX, Some("builtin:full-stack-developer")),
    ]);
    d.desk.set_health(
        CLAUDE,
        Some("kept out of this test so no Claude usage is spent.".into()),
        Duration::from_secs(3600),
    );
    let claude = d.seat("Claude");
    let picked = d.seat("Codex"); // the user had the designer selected
    let request = format!(
        "Make a tiny one-page coffee website as a team. One member pulls the three facts out of notes.txt; \
         another writes a short tagline and a two-line intro; another chooses a colour palette and fonts; \
         then one member builds index.html with inline CSS from all of that. Give the build step to seat {} \
         (the frontend developer) if it can work.",
        claude.id
    );
    let team = d
        .desk
        .start_team(&request, &picked.id, &[d.grant], None)
        .unwrap();
    let started = std::time::Instant::now();
    let team = loop {
        let t = d.store.team_run(&team.id).unwrap();
        if continuum_storage::TERMINAL_TEAM_STATES.contains(&t.state.as_str()) {
            break t;
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(900),
            "team took too long"
        );
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    };
    let steps = d.store.team_steps(&team.id).unwrap();
    let label = |id: &Option<String>| {
        d.store
            .seats()
            .unwrap()
            .into_iter()
            .find(|s| Some(&s.id) == id.as_ref())
            .map(|s| s.label)
            .unwrap_or_default()
    };
    let planner = steps
        .iter()
        .find(|s| s.plan_key.as_deref() == Some(PLAN_KEY))
        .unwrap();
    for (k, p) in d.events(&planner.id) {
        if ["coordinator", "plan", "assigned"].contains(&k.as_str()) {
            println!("orchestrator {k}: {p}");
        }
    }
    let at = |task: &DeskTask, kind: &str| {
        d.events(&task.id)
            .iter()
            .position(|(k, _)| k == kind)
            .map(|i| d.store.desk_events(&task.id).unwrap()[i].at)
    };
    for st in &steps {
        println!(
            "{:<10} {:<8} {:<10} {:<10} started={:?} finished={:?} deps={:?}",
            st.plan_key.clone().unwrap_or_default(),
            label(&st.seat_id),
            st.agent,
            st.state,
            at(st, "started"),
            at(st, "finished"),
            st.depends_on.len()
        );
    }
    println!(
        "team: {} {:?} after {:?}",
        team.state,
        team.detail,
        started.elapsed()
    );
    assert_eq!(team.state, "completed", "{:?}", team.detail);
    assert_eq!(
        planner.seat_id.as_deref(),
        Some(d.seat("Codex 3").id.as_str()),
        "the coordinator role plans"
    );
    assert!(
        steps.iter().all(|s| s.agent == CODEX),
        "nothing ran on the unavailable agent"
    );
    let work: Vec<&DeskTask> = steps
        .iter()
        .filter(|s| s.plan_key.as_deref() != Some(PLAN_KEY))
        .collect();
    let screens: std::collections::HashSet<_> = work.iter().map(|s| s.seat_id.clone()).collect();
    assert!(
        screens.len() >= 3,
        "work spread over several screens: {screens:?}"
    );
    // Some steps really overlapped in time.
    let spans: Vec<(i64, i64)> = work
        .iter()
        .filter_map(|s| Some((at(s, "started")?, at(s, "finished")?)))
        .collect();
    let overlapped = spans
        .iter()
        .enumerate()
        .any(|(i, a)| spans.iter().skip(i + 1).any(|b| a.0 < b.1 && b.0 < a.1));
    assert!(
        overlapped,
        "independent steps ran at the same time: {spans:?}"
    );
    let final_key = d.store.team_run(&team.id).unwrap().plan.unwrap()["final_step"]
        .as_str()
        .unwrap()
        .to_owned();
    let last = work
        .iter()
        .find(|s| s.plan_key.as_deref() == Some(final_key.as_str()))
        .unwrap();
    let page = std::fs::read_to_string(last.staging.clone().unwrap().join("index.html"))
        .unwrap()
        .to_lowercase();
    println!("index.html: {} bytes", page.len());
    assert!(
        page.contains("espresso") && page.contains("finland"),
        "the page uses the researched facts"
    );
}

#[test]
fn a_step_starts_only_when_everything_it_needs_has_completed() {
    let steps = vec![
        step("a", "organize", "completed", &[]),
        step("b", "summarize", "running", &[]),
        step("c", "index", "blocked", &["a", "b"]),
    ];
    assert_eq!(
        plan_advance(&steps),
        Advance::default(),
        "summarize still running"
    );
    let steps = vec![
        step("a", "organize", "completed", &[]),
        step("b", "summarize", "completed", &[]),
        step("c", "index", "blocked", &["a", "b"]),
    ];
    assert_eq!(plan_advance(&steps).queue, vec!["c".to_owned()]);
}

#[test]
fn a_failed_prerequisite_skips_what_depends_on_it_and_nothing_else() {
    let steps = vec![
        step("a", "organize", "failed", &[]),
        step("b", "summarize", "completed", &[]),
        step("c", "index", "blocked", &["a", "b"]),
        step("d", "review", "blocked", &["b"]),
    ];
    let next = plan_advance(&steps);
    assert_eq!(next.skip, vec![("c".to_owned(), "organize".to_owned())]);
    assert_eq!(next.queue, vec!["d".to_owned()]);
}

#[test]
fn relative_and_dotted_paths_are_refused() {
    let invalid = PathBuf::from("/nonexistent-invalid-path");
    assert_eq!(normalize(Path::new("reports/x.txt")), invalid);
    // An inner `.` is dropped by Rust's path parsing (`/u/./x` is `/u/x`),
    // so it can't change where a path points.
    assert_eq!(
        normalize(Path::new("/u/./x.txt")),
        PathBuf::from("/u/x.txt")
    );
    assert_eq!(normalize(Path::new("/u/a/../x.txt")), invalid);
}

fn move_action(from: &Path, to: &Path, overwrite: bool) -> DeskAction {
    DeskAction {
        id: 1,
        task_id: "t".into(),
        kind: "move".into(),
        payload: json!({ "from": from, "to": to, "overwrite": overwrite }),
        needs_approval: overwrite,
        state: "proposed".into(),
        outcome: None,
    }
}

#[test]
fn moves_stay_inside_folders_that_allow_changes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let reports = root.join("reports");
    let outside = root.join("outside");
    std::fs::create_dir_all(&reports).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, reports.join("escape")).unwrap();
    let grants = vec![Grant {
        id: 1,
        path: reports.clone(),
        kind: GrantKind::Folder,
        access: Access {
            read: true,
            send: true,
            modify: true,
        },
        created_at: 0,
        revoked_at: None,
    }];
    let file = |name: &str| {
        let p = reports.join(name);
        std::fs::write(&p, name).unwrap();
        p
    };
    // A normal move into a new subfolder works.
    let jan = file("jan.txt");
    assert!(apply_move(
        &move_action(&jan, &reports.join("2026-01/jan.txt"), false),
        &grants
    )
    .is_ok());
    assert!(reports.join("2026-01/jan.txt").exists());
    // Through a symlinked folder that points outside: refused.
    let feb = file("feb.txt");
    assert!(apply_move(
        &move_action(&feb, &reports.join("escape/feb.txt"), false),
        &grants
    )
    .is_err());
    assert!(!outside.join("feb.txt").exists());
    // Climbing out with `..`: refused.
    assert!(apply_move(
        &move_action(&feb, &reports.join("../feb.txt"), false),
        &grants
    )
    .is_err());
    // Overwriting needs the overwrite the user approved.
    let mar = file("mar.txt");
    let taken = file("taken.txt");
    assert!(apply_move(&move_action(&mar, &taken, false), &grants).is_err());
    assert_eq!(std::fs::read_to_string(&taken).unwrap(), "taken.txt");
    // Revoked: refused.
    let mut revoked = grants.clone();
    revoked[0].revoked_at = Some(1);
    assert!(apply_move(&move_action(&mar, &reports.join("m.txt"), false), &revoked).is_err());
    assert!(mar.exists());
}

#[test]
fn the_prompt_lists_only_shared_grants_and_says_codex_cant_change_files() {
    let g = |id, path: &str, send, modify| Grant {
        id,
        path: path.into(),
        kind: GrantKind::Folder,
        access: Access {
            read: true,
            send,
            modify,
        },
        created_at: 0,
        revoked_at: None,
    };
    let grants = vec![
        g(1, "/u/reports", true, true),
        g(2, "/u/private", false, false),
    ];
    let modifiable: Vec<&Grant> = grants.iter().filter(|g| g.access.modify).collect();
    let p = build_prompt(
        "Index these",
        Some("Your role for this task: Summarizer."),
        None,
        None,
        &grants,
        &[],
        &modifiable,
        Path::new("/s/out"),
    );
    assert!(p.contains("Your role for this task: Summarizer."));
    assert!(p.contains("/u/reports"));
    assert!(!p.contains("/u/private"));
    assert!(p.contains("You can't change the user's files"));
    assert!(p.contains(MOVES_FILE));
}
