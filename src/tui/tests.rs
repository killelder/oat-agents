// SPDX-License-Identifier: MIT
// Copyright (c) 2026 oat-agents contributors

use super::*;
use crate::event_log::{LogEntry, now_iso};
use crate::store::{DispatchRecord, RunRecord};
use ratatui::style::Color;
use ratatui::backend::TestBackend;
use std::cell::RefCell;
use std::collections::HashSet;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

/// A stand-in for the machine: sessions it calls alive, screens and diffs it hands back, and
/// every call that would have changed something, recorded.
#[derive(Default)]
struct RecordingControl {
    alive: HashSet<String>,
    screens: HashMap<String, String>,
    diffs: HashMap<String, String>,
    consoles: HashMap<PathBuf, String>,
    calls: RefCell<Vec<String>>,
}

impl RecordingControl {
    fn calls(&self) -> Vec<String> {
        self.calls.borrow().clone()
    }

    fn record(&self, call: String) {
        self.calls.borrow_mut().push(call);
    }
}

impl Control for RecordingControl {
    fn close_run(&self, run_id: &str) -> Result<String> {
        self.record(format!("close_run {run_id}"));
        Ok("closed".to_string())
    }

    fn clean_run(&self, run_id: &str) -> Result<String> {
        self.record(format!("clean_run {run_id}"));
        Ok("removed 2 worktrees".to_string())
    }

    fn type_input(&self, session: &str, input: &live::LiveInput) -> Result<()> {
        self.record(format!("type {session} {input:?}"));
        Ok(())
    }

    fn cursor(&self, _session: &str) -> Option<(u16, u16)> {
        None
    }

    fn screen_mode(&self, _session: &str) -> Option<live::ScreenMode> {
        None
    }

    fn capture(&self, session: &str) -> Result<String> {
        Ok(self.screens.get(session).cloned().unwrap_or_default())
    }

    fn capture_history(&self, session: &str) -> Result<String> {
        self.capture(session)
    }

    fn resize(&self, session: &str, cols: u16, rows: u16) -> Result<()> {
        self.record(format!("resize {session} {cols}x{rows}"));
        Ok(())
    }

    fn is_alive(&self, session: &str) -> bool {
        self.alive.contains(session)
    }

    fn diff(&self, worktree: &Path, _base: &str) -> Result<DiffReport> {
        let text = self
            .diffs
            .get(&worktree.display().to_string())
            .cloned()
            .unwrap_or_default();
        Ok(DiffReport {
            added: text.lines().filter(|line| line.starts_with('+')).count() as u32,
            removed: 0,
            text,
        })
    }

    fn console_live(&self, repo: &Path) -> bool {
        self.consoles.contains_key(repo)
    }

    fn console(&self, repo: &Path) -> Result<ConsoleHandle> {
        self.record(format!("console {}", repo.display()));
        Ok(ConsoleHandle {
            repo: repo.to_path_buf(),
            backend: "claude".to_string(),
            started_at: now_iso(),
            session: self
                .consoles
                .get(repo)
                .cloned()
                .unwrap_or_else(|| "oat_console-repo".to_string()),
            dir: None,
        })
    }

    fn stop_console(&self, repo: &Path) -> Result<String> {
        self.record(format!("stop_console {}", repo.display()));
        Ok("stopped".to_string())
    }

    fn copy(&self, text: &str) -> Result<()> {
        self.record(format!("copy {text:?}"));
        Ok(())
    }
}

struct Fixture {
    _dir: tempfile::TempDir,
    store: Store,
    log: EventLog,
    checklist: ChecklistStore,
}

const OPEN_RUN: &str = "run-a-open";
const CLOSED_RUN: &str = "run-b-closed";

fn entry(run_id: &str, dispatch_id: Option<&str>, agent: Option<&str>, event: &str, details: Value) -> LogEntry {
    LogEntry {
        timestamp: now_iso(),
        run_id: run_id.to_string(),
        dispatch_id: dispatch_id.map(str::to_string),
        agent: agent.map(str::to_string),
        event: event.to_string(),
        details: Some(details).filter(|details| !details.is_null()),
    }
}

/// Two Runs: an open one waiting on a person, whose meta-agent, worker (in a pod) and
/// reviewer (on the host though it asked for a pod, and already settled) are on record; and
/// a closed one that ran on the host.
fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::for_root(dir.path().join("runs"));
    let log = EventLog::for_dir(Some(dir.path().join("log")));
    let checklist = ChecklistStore::for_dir(Some(dir.path().join("checklists")));

    let open = RunRecord {
        id: OPEN_RUN.to_string(),
        name: "glaze".to_string(),
        repo: "/repos/pottery".to_string(),
        base_branch: "main".to_string(),
        backend: "claude".to_string(),
        created_at: now_iso(),
        closed_at: None,
        plugins: Vec::new(),
        meta_worktree: None,
        meta_dispatch_id: Some("dispatch-0".to_string()),
        goal: Some("# Glaze every pot\n\nThen fire the kiln.".to_string()),
        role_limits: Default::default(),
        role_settings: Default::default(),
    };
    store.create_run(&open).unwrap();
    store
        .create_run(&RunRecord {
            id: CLOSED_RUN.to_string(),
            closed_at: Some(now_iso()),
            goal: Some("Sweep the studio".to_string()),
            ..open.clone()
        })
        .unwrap();

    let meta = DispatchRecord {
        id: "dispatch-0".to_string(),
        run_id: OPEN_RUN.to_string(),
        role: "oat-meta".to_string(),
        backend: "claude".to_string(),
        worktree: "/repos/pottery.oat-glaze-meta".to_string(),
        branch: "oat/glaze/meta".to_string(),
        created_at: "2026-09-26T01:00:00.000000000Z".to_string(),
        env_id: None,
        image_id: None,
        env_skipped: None,
        settled: None,
        report: None,
        released_at: None,
        name: None,
        model: None,
        effort: None,
    };
    store.create_dispatch(&meta).unwrap();
    store
        .create_dispatch(&DispatchRecord {
            id: "dispatch-1".to_string(),
            role: "worker".to_string(),
            worktree: "/repos/pottery.oat-glaze-worker".to_string(),
            branch: "oat/glaze/worker".to_string(),
            created_at: "2026-09-26T01:01:00.000000000Z".to_string(),
            env_id: Some("oat-env-worker".to_string()),
            image_id: Some("sha256:0123456789abcdef".to_string()),
            ..meta.clone()
        })
        .unwrap();
    store
        .create_dispatch(&DispatchRecord {
            id: "dispatch-2".to_string(),
            role: "reviewer".to_string(),
            worktree: "/repos/pottery.oat-glaze-reviewer".to_string(),
            branch: "oat/glaze/reviewer".to_string(),
            created_at: "2026-09-26T01:02:00.000000000Z".to_string(),
            backend: "codex".to_string(),
            env_skipped: Some("this Run has no execution profile".to_string()),
            settled: Some(crate::store::Settlement::Succeeded),
            model: Some("gpt-5.5".to_string()),
            effort: Some("high".to_string()),
            ..meta.clone()
        })
        .unwrap();

    let details = |value: Value| value;
    for record in [
        entry(OPEN_RUN, None, None, events::RUN_CREATED, details(serde_json::json!({"big_plan": "Glaze every pot"}))),
        entry(OPEN_RUN, None, None, events::EXEC_PROFILE_SELECTED, serde_json::json!({"profile": "gb10"})),
        entry(OPEN_RUN, Some("dispatch-0"), Some("oat-meta"), events::AGENT_ENTER, serde_json::json!({"backend": "claude"})),
        entry(OPEN_RUN, Some("dispatch-1"), Some("worker"), events::AGENT_ENTER, serde_json::json!({"backend": "claude"})),
        entry(OPEN_RUN, Some("dispatch-2"), Some("reviewer"), events::AGENT_ENTER, serde_json::json!({"backend": "codex"})),
        entry(OPEN_RUN, Some("dispatch-2"), Some("reviewer"), events::AGENT_EXIT, serde_json::json!({"outcome": "succeeded"})),
        entry(OPEN_RUN, None, None, events::NEEDS_HUMAN, serde_json::json!({"message": "which glaze?"})),
        entry(CLOSED_RUN, None, None, events::EXEC_PROFILE_NONE, serde_json::json!({"profile": null})),
    ] {
        log.record(&record).unwrap();
    }

    checklist
        .replace_items(OPEN_RUN, vec!["glaze pots".to_string(), "fire kiln".to_string()])
        .unwrap();
    checklist.set_checked(OPEN_RUN, 1, true).unwrap();

    Fixture {
        _dir: dir,
        store,
        log,
        checklist,
    }
}

impl Fixture {
    fn snapshot(&self, run_id: &str) -> RunSnapshot {
        RunSnapshot::read(&self.store, &self.log, run_id).unwrap()
    }

    fn state(&self) -> TuiState {
        TuiState::with_projects(self.snapshot(OPEN_RUN), None)
    }

    fn picker(&self) -> Picker {
        Picker::new(model::run_summaries(&self.store, &self.log))
    }

    fn session_of(&self, role: &str) -> String {
        let snapshot = self.snapshot(OPEN_RUN);
        let agent = snapshot
            .agents()
            .into_iter()
            .find(|agent| agent.role.as_deref() == Some(role))
            .unwrap();
        agent.terminal_handle.unwrap()
    }
}

fn screen(width: u16, height: u16, paint: impl FnOnce(&mut Frame)) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(paint).unwrap();
    let buffer = terminal.backend().buffer();
    let mut out = String::new();
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            out.push_str(buffer[(x, y)].symbol());
        }
        out.push('\n');
    }
    out
}

/// The colour of the live pane's top-left corner.
fn live_border(state: &mut TuiState) -> Option<Color> {
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
    terminal.draw(|frame| draw(frame, state)).unwrap();
    let buffer = terminal.backend().buffer();
    (0..buffer.area.height).find_map(|y| {
        let row: String = (0..buffer.area.width).map(|x| buffer[(x, y)].symbol()).collect();
        let title = row.find("· live")?;
        let corner = row[..title].rfind('┌')?;
        let x = row[..corner].chars().count() as u16;
        Some(buffer[(x, y)].fg)
    })
}

fn select(state: &mut TuiState, role: &str) {
    let index = state
        .agents()
        .iter()
        .position(|agent| agent.role.as_deref() == Some(role))
        .unwrap();
    state.selected = index + 1;
}

#[test]
fn the_picker_lists_every_run_with_its_title_its_pod_and_who_it_waits_on() {
    let fx = fixture();
    let picker = fx.picker();
    let text = screen(160, 12, |frame| draw_runs(frame, &picker, fx.log.dir(), &HashMap::new()));
    assert!(text.contains(" oat-agents "), "{text}");
    assert!(text.contains("2 runs (1 running)"), "{text}");
    assert!(text.contains(OPEN_RUN) && text.contains(CLOSED_RUN), "{text}");
    assert!(text.contains("pottery"), "the repo's folder names the Run:\n{text}");
    assert!(
        text.contains("which glaze?") && !text.contains("Glaze every pot"),
        "an open question outranks the title:\n{text}"
    );
    assert!(text.contains("Sweep the studio"), "the goal's first line is the title:\n{text}");
    assert!(text.contains("pod:gb10"), "{text}");
    assert!(text.contains("host"), "{text}");
    assert!(text.contains("enter open"), "{text}");
    // Running first: the open Run heads the list.
    assert!(text.find(OPEN_RUN).unwrap() < text.find(CLOSED_RUN).unwrap(), "{text}");
}

#[test]
fn the_picker_opens_a_run_on_enter_or_the_right_arrow() {
    let fx = fixture();
    let control = RecordingControl::default();
    let mut picker = fx.picker();
    assert_eq!(picker.on_key(key(KeyCode::Enter), &control), PickerAction::Open(OPEN_RUN.into()));
    assert_eq!(picker.on_key(key(KeyCode::Right), &control), PickerAction::Open(OPEN_RUN.into()));
    picker.on_key(key(KeyCode::Down), &control);
    assert_eq!(picker.on_key(key(KeyCode::Enter), &control), PickerAction::Open(CLOSED_RUN.into()));
    assert_eq!(picker.on_key(key(KeyCode::Char('q')), &control), PickerAction::Quit);
}

#[test]
fn closing_a_run_from_the_picker_takes_a_deliberate_yes() {
    let fx = fixture();
    let control = RecordingControl::default();
    let mut picker = fx.picker();

    picker.on_key(key(KeyCode::Char('x')), &control);
    assert!(picker.confirming().is_some());
    picker.on_key(key(KeyCode::Char('n')), &control);
    assert_eq!(picker.notice(), Some("run-a-open left running"));
    assert!(control.calls().is_empty());

    picker.on_key(key(KeyCode::Char('x')), &control);
    picker.on_key(key(KeyCode::Char('y')), &control);
    assert_eq!(control.calls(), vec!["close_run run-a-open"]);
    assert_eq!(picker.notice(), Some("run-a-open closed"));
}

#[test]
fn a_finished_run_can_be_cleaned_from_the_picker_and_an_open_one_cannot() {
    let fx = fixture();
    let control = RecordingControl::default();
    let mut picker = fx.picker();

    picker.on_key(key(KeyCode::Char('c')), &control);
    assert_eq!(picker.notice(), Some("run-a-open is still running; close it first"));
    picker.on_key(key(KeyCode::Down), &control);
    picker.on_key(key(KeyCode::Char('x')), &control);
    assert_eq!(picker.notice(), Some("run-b-closed has nothing running"));
    picker.on_key(key(KeyCode::Char('c')), &control);
    assert_eq!(control.calls(), vec!["clean_run run-b-closed"]);
}

#[test]
fn the_meta_agent_is_named_under_meta_as_its_launch_named_it() {
    let fx = fixture();
    let state = fx.state();
    let meta = state.agents().iter().find(|agent| agent.is_meta()).unwrap();
    assert_eq!(meta.hash_id, crate::event_log::hash_id("meta", "glaze", "dispatch-0"));
    assert_eq!(
        meta.terminal_handle.as_deref(),
        Some(crate::session::tmux::Tmux::session_name(&meta.hash_id).as_str())
    );
}

#[test]
fn the_run_view_names_every_dispatch_where_it_runs_and_the_keys() {
    let fx = fixture();
    let mut state = fx.state();
    let text = screen(160, 24, |frame| draw(frame, &mut state));
    assert!(text.contains(" run-a-open "), "{text}");
    assert!(text.contains("3 agents (2 active)"), "{text}");
    for agent in state.agents() {
        assert!(text.contains(&agent.hash_id), "{} missing:\n{text}", agent.hash_id);
    }
    assert!(text.contains("pod:oat-env-worker"), "{text}");
    assert!(text.contains("HOST (no pod)"), "{text}");
    assert!(
        text.contains("gpt-5.5 high"),
        "a Codex reviewer, with no transcript to read, shows the model it was launched on:\n{text}"
    );
    assert!(text.contains("succeeded at"), "a finished agent says how it ended:\n{text}");
    assert!(text.contains("finished"), "the rule separates live from finished:\n{text}");
    assert!(text.contains(WAITING_MARK), "the meta-agent that asked is marked:\n{text}");
    assert!(text.contains(" timeline "), "{text}");
    assert!(text.contains("↑↓ agent"), "{text}");
    assert!(text.contains("e events:all"), "{text}");
    assert!(text.contains("ctrl+\\ console"), "{text}");
    assert!(text.contains("ctrl+l checklist"), "{text}");
}

#[test]
fn a_codex_reviewer_shows_the_tokens_and_cost_its_codex_session_recorded() {
    let fx = fixture();
    let codex = tempfile::tempdir().unwrap();
    let day = codex.path().join("2026/09/26");
    fs::create_dir_all(&day).unwrap();
    let usage = serde_json::json!({"input_tokens": 1_000_000, "cached_input_tokens": 400_000,
                                   "cache_write_input_tokens": 0, "output_tokens": 20_000});
    let lines = [
        serde_json::json!({"type": "session_meta", "payload": {"id": "s", "session_id": "s",
            "cwd": "/repos/pottery.oat-glaze-reviewer", "source": "cli"}}),
        serde_json::json!({"type": "turn_context", "payload": {"model": "gpt-6-sol", "effort": "xhigh"}}),
        serde_json::json!({"type": "event_msg", "payload": {"type": "token_count", "info": {
            "total_token_usage": usage, "last_token_usage": usage}}}),
    ];
    let rollout = lines.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n");
    fs::write(day.join("rollout-s.jsonl"), rollout).unwrap();

    let mut state = fx.state();
    let mut spend = SpendIndex::new(Some(codex.path().to_owned()));
    state.refresh_spend(&mut spend);
    let text = screen(160, 24, |frame| draw(frame, &mut state));
    // 600k fresh + 400k cached + 20k out; $1.20 + $0.08 + $0.20 at gpt-6-sol's rates.
    assert!(text.contains("1.0M    $1.48"), "{text}");
    assert!(text.contains("gpt-6-sol xhigh"), "what the session ran on, not its launch:\n{text}");
}

#[test]
fn selecting_a_dispatch_narrows_the_timeline_to_its_own_entries() {
    let fx = fixture();
    // A second Dispatch of the same role must not leak into the first one's timeline.
    fx.log
        .record(&entry(OPEN_RUN, Some("dispatch-3"), Some("worker"), events::AGENT_EXIT, Value::Null))
        .unwrap();
    let mut state = fx.state();
    assert_eq!(state.visible_events().len(), 8, "all agents shows every entry");
    select(&mut state, "worker");
    let events: Vec<String> = state
        .visible_events()
        .iter()
        .filter_map(|row| string_field(row, "event"))
        .collect();
    assert_eq!(events, vec![events::AGENT_ENTER.to_string()]);
}

/// Presses ↑ to the top of the roster, then ↓ until `role` is selected.
fn arrow_to(state: &mut TuiState, control: &RecordingControl, role: &str) {
    for _ in 0..=state.agents().len() {
        state.on_key_with(key(KeyCode::Up), control);
    }
    for _ in 0..state.agents().len() {
        if state.selected_agent().and_then(|agent| agent.role.as_deref()) == Some(role) {
            return;
        }
        state.on_key_with(key(KeyCode::Down), control);
    }
    assert_eq!(state.selected_agent().and_then(|agent| agent.role.as_deref()), Some(role));
}

#[test]
fn the_arrows_pick_an_agent_and_its_page_follows_on_the_tab_last_chosen() {
    let fx = fixture();
    let session = fx.session_of("worker");
    let mut control = RecordingControl::default();
    control.alive.insert(session.clone());
    control.screens.insert(session, "running 3 tests ... ok".to_string());
    let mut state = fx.state();
    state.refresh_sessions(&control);

    // Every agent at once is only the Run's timeline.
    assert_eq!(state.tabs(), &[Tab::Timeline]);
    assert_eq!(state.tab(), Tab::Timeline);

    arrow_to(&mut state, &control, "worker");
    assert_eq!(state.tabs(), &[Tab::Live, Tab::Diff, Tab::Timeline, Tab::Log]);
    assert_eq!(state.tab(), Tab::Live, "a running agent opens on its screen");
    state.refresh_preview(&control);
    let text = screen(120, 30, |frame| draw(frame, &mut state));
    assert!(text.contains("running 3 tests"), "{text}");

    state.on_key_with(key(KeyCode::Right), &control);
    state.on_key_with(key(KeyCode::Right), &control);
    assert_eq!(state.tab(), Tab::Timeline);
    let text = screen(120, 30, |frame| draw(frame, &mut state));
    assert!(text.contains("· timeline "), "{text}");
    assert!(text.contains("agent_enter"), "{text}");

    // A finished agent keeps the timeline chosen, and has no screen to watch.
    arrow_to(&mut state, &control, "reviewer");
    assert_eq!(state.tab(), Tab::Timeline);
    assert!(state.preview.is_none());
}

#[test]
fn the_event_filter_cycles_through_all_lifecycle_and_decisions() {
    let fx = fixture();
    let control = RecordingControl::default();
    let mut state = fx.state();
    state.on_key_with(key(KeyCode::Char('e')), &control);
    assert_eq!(state.filter(), EventFilter::Lifecycle);
    assert_eq!(state.visible_events().len(), 4);
    state.on_key_with(key(KeyCode::Char('e')), &control);
    assert_eq!(state.filter(), EventFilter::Decisions);
    assert_eq!(state.visible_events().len(), 1, "the question to a person is a decision point");
    state.on_key_with(key(KeyCode::Char('e')), &control);
    assert_eq!(state.filter(), EventFilter::All);
}

#[test]
fn selecting_a_live_agent_shows_its_screen_and_enter_hands_it_every_key() {
    let fx = fixture();
    let session = fx.session_of("worker");
    let mut control = RecordingControl::default();
    control.alive.insert(session.clone());
    control
        .screens
        .insert(session.clone(), "$ cargo test\nrunning 3 tests ... ok".to_string());
    let mut state = fx.state();
    state.refresh_sessions(&control);
    select(&mut state, "worker");
    state.sync_page(&control);

    // No key opens the page: selecting the agent is enough.
    assert_eq!(state.tab(), Tab::Live);
    assert!(!state.typing(), "the live tab opens watching, not typing");
    state.refresh_preview(&control);

    let text = screen(120, 30, |frame| draw(frame, &mut state));
    assert!(text.contains("running 3 tests"), "the screen shows while watching:\n{text}");
    assert!(text.contains("· live ─"), "{text}");
    assert!(text.contains("enter type"), "the keys are in the hints, not the title:\n{text}");
    assert_eq!(live_border(&mut state), Some(Color::DarkGray), "the pane is grey until enter");
    state.fit_preview(&control);

    // Watching, keys stay with the view: PgDn scrolls rather than reaching the agent.
    state.on_key_with(key(KeyCode::PageDown), &control);
    assert!(
        !control.calls().iter().any(|call| call.starts_with("type ")),
        "{:?}",
        control.calls()
    );

    state.on_key_with(key(KeyCode::Enter), &control);
    assert!(state.typing(), "enter steps into the agent's terminal");
    let text = screen(120, 30, |frame| draw(frame, &mut state));
    assert!(text.contains("live · typing"), "{text}");
    assert!(text.contains("ctrl+] stop typing"), "{text}");
    assert_eq!(live_border(&mut state), Some(Color::Cyan), "typing lights the pane");

    state.on_key_with(key(KeyCode::Char('q')), &control);
    state.on_key_with(key(KeyCode::Enter), &control);
    assert!(state.typing(), "q is the agent's while typing");
    let calls = control.calls();
    assert!(calls.contains(&format!("type {session} Text(\"q\")")), "{calls:?}");
    assert!(calls.contains(&format!("type {session} Key(\"Enter\")")), "{calls:?}");
    assert!(calls.iter().any(|call| call.starts_with(&format!("resize {session}"))), "{calls:?}");

    state.on_key_with(ctrl(']'), &control);
    assert!(!state.typing());
    state.on_key_with(key(KeyCode::Right), &control);
    assert_eq!(state.tab(), Tab::Diff);
    assert!(!state.typing());
    state.on_key_with(key(KeyCode::Right), &control);
    assert_eq!(state.tab(), Tab::Timeline, "the timeline sits left of the log");
    state.on_key_with(key(KeyCode::Right), &control);
    assert_eq!(state.tab(), Tab::Log);
    state.on_key_with(key(KeyCode::Left), &control);
    assert_eq!(state.tab(), Tab::Timeline);
    assert_eq!(state.on_key_with(key(KeyCode::Esc), &control), Action::Back);
}

#[test]
fn the_diff_tab_shows_what_the_worktree_changed() {
    let fx = fixture();
    let session = fx.session_of("worker");
    let mut control = RecordingControl::default();
    control.alive.insert(session);
    control.diffs.insert(
        "/repos/pottery.oat-glaze-worker".to_string(),
        "diff --git a/x b/x\n+added line".to_string(),
    );
    let mut state = fx.state();
    select(&mut state, "worker");
    state.sync_page(&control);
    state.on_key_with(key(KeyCode::Right), &control);
    let text = screen(120, 30, |frame| draw(frame, &mut state));
    assert!(text.contains("added line"), "{text}");
    assert!(text.contains("since main"), "{text}");
}

#[test]
fn a_finished_agent_has_its_timeline_and_its_log_which_says_where_it_ran() {
    let fx = fixture();
    let control = RecordingControl::default();
    let mut state = fx.state();
    select(&mut state, "reviewer");
    state.sync_page(&control);
    assert_eq!(state.tabs(), &[Tab::Timeline, Tab::Log]);
    assert_eq!(state.tab(), Tab::Log, "the live tab it would have shown falls back to the log");
    let text = screen(120, 30, |frame| draw(frame, &mut state));
    assert!(text.contains("HOST (no pod): this Run has no execution profile"), "{text}");
    assert!(text.contains("outcome succeeded"), "{text}");
    assert!(text.contains("agent_exit"), "without a transcript the log's own record shows:\n{text}");
    assert!(
        text.contains("Codex keeps no transcript") && !text.contains("Claude Code"),
        "a Codex agent is not told about Claude Code's sessions:\n{text}"
    );

    let mut state = fx.state();
    select(&mut state, "worker");
    state.sync_page(&control);
    state.on_key_with(key(KeyCode::Left), &control);
    assert_eq!(state.tab(), Tab::Log);
    let text = screen(120, 30, |frame| draw(frame, &mut state));
    assert!(text.contains("env pod:oat-env-worker   image 0123456789ab"), "{text}");
}

#[test]
fn closing_a_run_from_its_view_takes_a_deliberate_yes() {
    let fx = fixture();
    let control = RecordingControl::default();
    let mut state = fx.state();
    assert_eq!(state.on_key_with(key(KeyCode::Char('x')), &control), Action::Continue);
    assert!(state.closing());
    let text = screen(160, 24, |frame| draw(frame, &mut state));
    assert!(text.contains("close run-a-open and stop 2 live agents"), "{text}");
    assert_eq!(
        state.on_key_with(key(KeyCode::Char('y')), &control),
        Action::CloseRun(OPEN_RUN.to_string())
    );
    state.on_key_with(key(KeyCode::Char('x')), &control);
    assert_eq!(state.on_key_with(key(KeyCode::Char('n')), &control), Action::Continue);
    assert_eq!(state.notice(), Some("left running"));
}

#[test]
fn the_checklist_panel_shows_the_runs_items_and_how_many_are_done() {
    let fx = fixture();
    let mut panel = ChecklistPanel::new();
    panel.open_for(OPEN_RUN.to_string());
    panel.refresh(Some(&fx.checklist), Some(&fx.store));
    let text = screen(100, 30, |frame| checklist_panel::draw(frame, &panel));
    assert!(text.contains("checklist · 1/2"), "{text}");
    assert!(text.contains("[x] 1. glaze pots"), "{text}");
    assert!(text.contains("[ ] 2. fire kiln"), "{text}");
}

#[test]
fn a_linked_checklist_item_shows_its_work_and_flags_work_finished_but_unchecked() {
    let fx = fixture();
    let dispatch = |id: &str, name: &str, settled: Option<crate::store::Settlement>, released: bool| DispatchRecord {
        id: id.to_string(),
        run_id: OPEN_RUN.to_string(),
        role: "worker".to_string(),
        backend: "claude".to_string(),
        worktree: String::new(),
        branch: String::new(),
        created_at: format!("2026-09-26T02:00:0{}.000000000Z", id.len()),
        env_id: None,
        image_id: None,
        env_skipped: None,
        settled,
        report: None,
        released_at: released.then(now_iso),
        name: Some(name.to_string()),
        model: None,
        effort: None,
    };
    fx.store
        .create_dispatch(&dispatch("dispatch-g", "glaze", Some(crate::store::Settlement::Succeeded), true))
        .unwrap();
    fx.store.create_dispatch(&dispatch("dispatch-k1", "kiln-fix1", None, false)).unwrap();
    fx.checklist
        .replace_items(OPEN_RUN, vec!["glaze pots".into(), "fire kiln".into(), "sweep".into()])
        .unwrap();
    fx.checklist.set_link(OPEN_RUN, 1, Some("glaze".into())).unwrap();
    fx.checklist.set_link(OPEN_RUN, 2, Some("kiln".into())).unwrap();

    let mut panel = ChecklistPanel::new();
    panel.open_for(OPEN_RUN.to_string());
    panel.refresh(Some(&fx.checklist), Some(&fx.store));
    let text = screen(120, 30, |frame| checklist_panel::draw(frame, &panel));
    assert!(text.contains("[ ] 1. glaze pots ? · worker glaze succeeded, released"), "{text}");
    assert!(text.contains("[ ] 2. fire kiln · worker kiln-fix1 active"), "{text}");
    assert!(text.contains("[ ] 3. sweep "), "{text}");
    assert!(!text.contains("3. sweep ·"), "an unlinked item shows no progress:\n{text}");
}

#[test]
fn the_console_window_has_a_screen_and_a_log_and_nothing_to_close_but_itself() {
    let control = RecordingControl::default();
    let handle = control.console(Path::new("/repos/pottery")).unwrap();
    let mut state = console_state(&handle, None);
    assert_eq!(state.agents().len(), 1);
    state.selected = 1;
    assert_eq!(state.tabs(), &[Tab::Live, Tab::Log]);
    assert_eq!(state.agents()[0].hash_id, "console-pottery");

    let text = screen(160, 24, |frame| draw(frame, &mut state));
    assert!(text.contains("x stop console"), "{text}");
    assert!(!text.contains("checklist"), "the console has no Run, so no checklist:\n{text}");

    state.on_key_with(key(KeyCode::Char('x')), &control);
    assert_eq!(state.on_key_with(key(KeyCode::Char('y')), &control), Action::StopConsole);
    state.on_key_with(key(KeyCode::Char('x')), &control);
    state.on_key_with(key(KeyCode::Esc), &control);
    assert_eq!(state.notice(), Some("console left running"));
}

#[test]
fn the_console_key_opens_the_repository_the_view_was_started_in() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().canonicalize().unwrap();
    assert!(std::process::Command::new("git").arg("init").arg("-q").arg(&repo).status().unwrap().success());
    let inside = repo.join("src").join("deep");
    std::fs::create_dir_all(&inside).unwrap();
    assert_eq!(console_target(&inside), repo);

    let outside = tempfile::tempdir().unwrap();
    let plain = outside.path().canonicalize().unwrap();
    assert_eq!(console_target(&plain), plain, "outside a repository it is the directory itself");

    assert!(is_console_toggle(&ctrl('\\')));
    assert!(is_console_toggle(&key(KeyCode::F(2))));
}

/// Where `needle` is drawn on a screen from `screen`, as a terminal cell.
fn cell_of(text: &str, needle: &str) -> (u16, u16) {
    text.lines()
        .enumerate()
        .find_map(|(row, line)| {
            let at = line.find(needle)?;
            Some((line[..at].chars().count() as u16, row as u16))
        })
        .unwrap_or_else(|| panic!("{needle:?} is not on screen:\n{text}"))
}

/// A worker's page open on its live screen, drawn once so the box is placed.
fn watching_worker(fx: &Fixture, screen_text: &str) -> (TuiState, RecordingControl, String) {
    let session = fx.session_of("worker");
    let mut control = RecordingControl::default();
    control.alive.insert(session.clone());
    control.screens.insert(session.clone(), screen_text.to_string());
    let mut state = fx.state();
    state.refresh_sessions(&control);
    select(&mut state, "worker");
    state.sync_page(&control);
    state.refresh_preview(&control);
    let text = screen(120, 30, |frame| draw(frame, &mut state));
    (state, control, text)
}

#[test]
fn dragging_across_the_live_screen_copies_what_it_crossed_without_moving_the_screen() {
    let fx = fixture();
    let (mut state, control, text) =
        watching_worker(&fx, "$ cargo test\nrunning 3 tests ... ok\ntest result: ok");
    let (from_col, from_row) = cell_of(&text, "cargo test");
    let (to_col, to_row) = cell_of(&text, "3 tests");

    state.on_press(from_col, from_row);
    state.on_drag(to_col, to_row, &control);
    state.on_release(&control);

    assert!(
        control.calls().contains(&"copy \"cargo test\\nrunning 3\"".to_string()),
        "{:?}",
        control.calls()
    );
    assert_eq!(state.notice(), Some("copied 2 lines"));
    let after = screen(120, 30, |frame| draw(frame, &mut state));
    assert_eq!(
        cell_of(&after, "running 3"),
        cell_of(&text, "running 3"),
        "reading back starts where the live screen stood:\n{after}"
    );
    assert!(after.contains("live · scroll"), "{after}");

    // A click is not a drag: it puts the selection down and copies nothing.
    state.on_press(from_col, from_row);
    state.on_release(&control);
    assert!(!state.preview.as_ref().unwrap().has_selection());
    assert_eq!(control.calls().iter().filter(|call| call.starts_with("copy ")).count(), 1);
}

#[test]
fn v_selects_with_the_keys_and_y_copies() {
    let fx = fixture();
    let (mut state, control, _) =
        watching_worker(&fx, "$ cargo test\nrunning 3 tests ... ok\ntest result: ok");

    state.on_key_with(key(KeyCode::Char('v')), &control);
    let text = screen(120, 30, |frame| draw(frame, &mut state));
    assert!(text.contains("live · select"), "{text}");
    assert!(text.contains("y copy"), "{text}");

    // The cursor starts on the newest line: up one, mark, then across to the end of "running".
    state.on_key_with(key(KeyCode::Up), &control);
    state.on_key_with(key(KeyCode::Char('v')), &control);
    for _ in 0..6 {
        state.on_key_with(key(KeyCode::Right), &control);
    }
    // The arrows moved the cursor rather than picking another agent or tab.
    assert_eq!(state.tab(), Tab::Live);
    assert_eq!(state.selected_agent().and_then(|agent| agent.role.as_deref()), Some("worker"));
    state.on_key_with(key(KeyCode::Char('y')), &control);
    assert!(
        control.calls().contains(&"copy \"running\"".to_string()),
        "{:?}",
        control.calls()
    );
    assert!(!state.preview.as_ref().unwrap().selecting_with_keys());
    assert!(
        !control.calls().iter().any(|call| call.starts_with("type ")),
        "selecting never types at the agent: {:?}",
        control.calls()
    );

    // With nothing marked, y takes the cursor's whole line; esc then leaves reading back.
    state.on_key_with(key(KeyCode::Char('v')), &control);
    state.on_key_with(key(KeyCode::Char('y')), &control);
    assert!(control.calls().contains(&"copy \"test result: ok\"".to_string()), "{:?}", control.calls());
    state.on_key_with(key(KeyCode::Esc), &control);
    assert!(!state.preview.as_ref().unwrap().scrolling());
}

#[test]
fn a_copy_reaches_the_terminal_as_base64() {
    assert_eq!(control::base64(b""), "");
    assert_eq!(control::base64(b"f"), "Zg==");
    assert_eq!(control::base64(b"fo"), "Zm8=");
    assert_eq!(control::base64(b"foo"), "Zm9v");
    assert_eq!(control::base64("選取".as_bytes()), "6YG45Y+W");
}

#[test]
fn every_key_is_listed_in_at_most_three_rows_no_wider_than_the_cap() {
    let fx = fixture();
    let state = fx.state();
    // Overview, a wide terminal: every hint shows, wrapped rather than run across it.
    let rows = menu::lines(&state.menu(), 240);
    let shown: String = rows.iter().map(|row| row.to_string() + "\n").collect();
    for item in state.menu().iter().flatten() {
        assert!(shown.contains(item.key) && shown.contains(&item.desc), "{} missing:\n{shown}", item.key);
    }
    assert!((2..=menu::MAX_ROWS).contains(&rows.len()), "{shown}");
    assert!(rows.iter().all(|row| row.width() <= menu::MAX_WIDTH as usize), "{shown}");

    // Narrow, the rows stay three and the way out stays.
    let rows = menu::lines(&state.menu(), 50);
    assert!(rows.len() <= menu::MAX_ROWS);
    assert!(rows.iter().all(|row| row.width() <= 50));
    assert!(rows.last().unwrap().to_string().contains("q quit"));

    let (mut state, _control, _) = watching_worker(&fx, "$ cargo test");
    let text = screen(160, 30, |frame| draw(frame, &mut state));
    for key in ["enter type", "v/drag select", "←→ tab:live", "x close run", "ctrl+l checklist", "q quit"] {
        assert!(text.contains(key), "{key} missing:\n{text}");
    }
}

#[test]
fn the_no_transcript_note_names_the_agents_own_backend() {
    assert_eq!(no_transcript_note(Some("claude"), true), "No transcript found for this worktree yet.");
    assert_eq!(no_transcript_note(Some("claude"), false), "Claude Code's session directory is not reachable.");
    for reachable in [true, false] {
        assert!(no_transcript_note(Some("codex"), reachable).starts_with("Codex keeps no transcript"));
        assert!(!no_transcript_note(None, reachable).contains("Claude Code"));
    }
}

// --- TUI & Event Logging test additions (Group 43) -----------------------------------------
// UI state of the timeline, how the roster stays in step with the Store and the workflow
// log, and the status each Dispatch shows. Techniques are named on each test: equivalence
// partitioning (EP) or boundary value analysis (BVA).

/// A view of no agent with one timeline row per given event, `seq` counting from 0.
fn timeline_of(events: &[&str]) -> TuiState {
    let mut state = TuiState::empty("run-timeline".to_string(), None);
    let rows = events
        .iter()
        .enumerate()
        .map(|(seq, event)| {
            serde_json::json!({
                "time": format!("2026-09-26T01:{:02}:{:02}Z", seq / 60, seq % 60),
                "event": event,
                "seq": seq,
            })
        })
        .collect();
    state.refresh_rows(Vec::new(), rows);
    state
}

fn notes(count: usize) -> TuiState {
    timeline_of(&vec![events::NOTE; count])
}

fn shift(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::SHIFT)
}

/// BVA on the number of rows against the default ten-row viewport: none, one, one short,
/// exactly full, and one over.
#[test]
fn the_timeline_position_readout_holds_at_every_size_around_its_viewport() {
    // (rows, first visible row, last visible row)
    for (rows, first, last) in [(0, 0, 0), (1, 1, 1), (9, 1, 9), (10, 1, 10), (11, 2, 11)] {
        let state = notes(rows);
        assert_eq!(state.viewport_rows(), 10);
        assert_eq!(state.position(), (first, rows), "{rows} rows");
        assert_eq!(state.last_row(), last, "{rows} rows");
        assert_eq!(state.window().len(), rows.min(10), "{rows} rows");
        assert!(state.following(), "a new view follows the newest entry");
    }
}

/// BVA on scrolling: one row up from the tail leaves follow, scrolling past either end
/// clamps, and reaching the last row again rejoins follow.
#[test]
fn scrolling_the_timeline_clamps_at_both_ends_and_rejoins_follow_at_the_tail() {
    let mut state = notes(25);
    assert_eq!(state.position(), (16, 25));

    state.scroll_timeline(-1);
    assert_eq!(state.position(), (15, 25));
    assert!(!state.following(), "scrolling up leaves follow");

    state.scroll_timeline(-100);
    assert_eq!(state.position(), (1, 25));
    assert_eq!(state.last_row(), 10);

    state.scroll_timeline(14);
    assert_eq!(state.position(), (15, 25));
    assert!(!state.following(), "one row short of the tail is not the tail");

    state.scroll_timeline(1);
    assert_eq!(state.position(), (16, 25));
    assert!(state.following(), "the last row rejoins follow");

    state.scroll_timeline(100);
    assert_eq!(state.position(), (16, 25));
    assert!(state.following());
}

#[test]
fn a_timeline_that_fits_its_viewport_cannot_leave_follow() {
    let mut state = notes(10);
    state.scroll_timeline(-1);
    assert_eq!(state.position(), (1, 10));
    assert!(state.following());
    let mut empty = notes(0);
    empty.scroll_timeline(-1);
    empty.scroll_timeline(1);
    assert_eq!(empty.position(), (0, 0));
    assert!(empty.window().is_empty());
}

#[test]
fn the_keys_and_the_wheel_scroll_the_timeline_by_a_row_a_page_or_to_an_end() {
    let control = RecordingControl::default();
    let mut state = notes(40);
    assert_eq!(state.tab(), Tab::Timeline);
    assert_eq!(state.position(), (31, 40));

    state.on_key_with(shift(KeyCode::Up), &control);
    assert_eq!(state.position(), (30, 40), "shift+↑ is one row");
    state.on_key_with(key(KeyCode::PageUp), &control);
    assert_eq!(state.position(), (20, 40), "page up is one viewport");
    state.on_scroll(true, &control);
    assert_eq!(state.position(), (17, 40), "the wheel is three rows");
    state.on_key_with(key(KeyCode::Char('g')), &control);
    assert_eq!(state.position(), (1, 40));
    assert!(!state.following());
    state.on_key_with(key(KeyCode::PageUp), &control);
    assert_eq!(state.position(), (1, 40), "page up at the top stays at the top");
    state.on_key_with(shift(KeyCode::Down), &control);
    state.on_scroll(false, &control);
    assert_eq!(state.position(), (5, 40));
    state.on_key_with(key(KeyCode::PageDown), &control);
    assert_eq!(state.position(), (15, 40));
    state.on_key_with(key(KeyCode::End), &control);
    assert_eq!(state.position(), (31, 40));
    assert!(state.following());
    state.on_key_with(key(KeyCode::Home), &control);
    assert_eq!(state.position(), (1, 40));
}

/// Status synchronization: while following, entries that arrive on the next poll come into
/// view; while reading back, the rows being read stay where they are.
#[test]
fn new_entries_scroll_into_view_only_while_the_timeline_follows() {
    let control = RecordingControl::default();
    let mut state = notes(25);
    state.on_key_with(key(KeyCode::Char('g')), &control);
    state.scroll_timeline(3);
    assert_eq!(state.position(), (4, 25));

    state.refresh_rows(Vec::new(), notes(30).events);
    assert_eq!(state.position(), (4, 30), "reading back is not disturbed by a poll");

    state.on_key_with(key(KeyCode::Char('G')), &control);
    assert_eq!(state.position(), (21, 30));
    state.refresh_rows(Vec::new(), notes(35).events);
    assert_eq!(state.position(), (26, 35), "following shows the newest entries");
    assert_eq!(state.last_row(), 35);
}

/// A log that shrinks (a Run re-read after its file was replaced) must not leave the view
/// scrolled past its end.
#[test]
fn a_shorter_log_on_the_next_poll_pulls_the_scroll_back_inside_it() {
    let mut state = notes(40);
    state.scroll_timeline(-5);
    assert_eq!(state.position(), (26, 40));
    state.refresh_rows(Vec::new(), notes(12).events);
    assert_eq!(state.position(), (3, 12));
    assert_eq!(state.window().len(), 10);
}

/// BVA on the viewport: zero is raised to one row, never a view that shows nothing.
#[test]
fn a_viewport_of_zero_rows_is_raised_to_one() {
    let mut state = notes(5);
    state.set_viewport(0);
    assert_eq!(state.viewport_rows(), 1);
    assert_eq!(state.window().len(), 1);
    assert_eq!(state.position(), (5, 5));
    state.set_viewport(1);
    assert_eq!(state.position(), (5, 5));
    // The viewport is a terminal's height, so a u16 at most.
    state.set_viewport(u16::MAX as usize);
    assert_eq!(state.position(), (1, 5));
    assert_eq!(state.last_row(), 5);
}

/// Changing the filter to one that matches fewer entries keeps the window inside them.
#[test]
fn narrowing_the_filter_keeps_the_scroll_inside_what_is_left() {
    let control = RecordingControl::default();
    let mut rows = vec![events::INBOX_MESSAGE; 20];
    rows.extend([events::AGENT_ENTER; 5]);
    let mut state = timeline_of(&rows);
    state.on_key_with(key(KeyCode::Char('g')), &control);
    state.scroll_timeline(14);
    assert_eq!(state.position(), (15, 25));

    state.on_key_with(key(KeyCode::Char('e')), &control);
    assert_eq!(state.filter(), EventFilter::Lifecycle);
    assert_eq!(state.position(), (1, 5));
    assert_eq!(state.window().len(), 5);

    state.on_key_with(key(KeyCode::Char('e')), &control);
    assert_eq!(state.filter(), EventFilter::Decisions);
    assert_eq!(state.position(), (0, 0), "no decision was recorded");
    assert!(state.window().is_empty());
}

/// EP over every event the core writes: which filter shows it.
#[test]
fn every_logged_event_falls_in_exactly_the_filters_it_belongs_to() {
    use crate::event_log::events::*;
    let lifecycle = [AGENT_ENTER, AGENT_EXIT];
    let decisions = [DECISION, DELEGATION, REVIEW_RESULT, RETRY, BLOCKER, NOTE, NEEDS_HUMAN, HUMAN_ANSWER];
    let neither = [
        RUN_CREATED, INBOX_MESSAGE, INBOX_REPLY, INBOX_ACK, INBOX_TIMEOUT, WORKTREE_REMOVED,
        RUN_CLOSED, CHECKLIST_UPDATED, ENV_CREATED, ENV_READY, ENV_DESTROYED, ENV_IMAGE_BUILT,
        ENV_REAPED, EXEC_PROFILE_SELECTED, EXEC_PROFILE_NONE, ENV_SKIPPED, PLUGINS_RESOLVED,
        DISPATCH_QUEUED, DISPATCH_DEQUEUED, QUEUED_LAUNCH_FAILED, DISPATCH_DROPPED,
        "an-event-from-a-newer-version",
    ];
    for event in lifecycle.iter().chain(&decisions).chain(&neither) {
        assert!(EventFilter::All.accepts(event), "{event}");
        assert_eq!(EventFilter::Lifecycle.accepts(event), lifecycle.contains(event), "{event}");
        assert_eq!(EventFilter::Decisions.accepts(event), decisions.contains(event), "{event}");
    }
    // `log record` takes these spellings and stores the canonical names above.
    assert!(!EventFilter::Decisions.accepts("needs-human"));
}

#[test]
fn the_filter_cycle_returns_to_all_after_three_steps_with_its_labels() {
    let mut filter = EventFilter::All;
    let mut labels = Vec::new();
    for _ in 0..3 {
        labels.push(filter.label());
        filter = filter.next();
    }
    assert_eq!(filter, EventFilter::All);
    assert_eq!(labels, ["all", "lifecycle", "decisions"]);
}

/// `f` reads as "follow: on/off" in the key bar. Turning it off while watching the tail
/// should hold the rows on screen still; today the view jumps to the first entry instead,
/// because the scroll offset was never set while following.
#[test]
#[ignore = "bug: turning follow off with `f` jumps the timeline to its first entry"]
fn turning_follow_off_holds_the_timeline_where_it_was() {
    let control = RecordingControl::default();
    let mut state = notes(25);
    assert_eq!(state.position(), (16, 25));
    state.on_key_with(key(KeyCode::Char('f')), &control);
    assert!(!state.following());
    assert_eq!(state.position(), (16, 25));
}

#[test]
fn turning_follow_back_on_returns_to_the_newest_entries() {
    let control = RecordingControl::default();
    let mut state = notes(25);
    state.on_key_with(key(KeyCode::Char('g')), &control);
    state.on_key_with(key(KeyCode::Char('f')), &control);
    assert!(state.following());
    assert_eq!(state.position(), (16, 25));
    // `f` only acts on the timeline.
    let fx = fixture();
    let mut state = fx.state();
    select(&mut state, "reviewer");
    assert_eq!(state.tab(), Tab::Log, "a finished agent opens on its log");
    state.on_key_with(key(KeyCode::Char('f')), &control);
    assert!(state.following());
}

// --- Status synchronization: the roster against the Store and the log ----------------------

fn roles(state: &TuiState) -> Vec<String> {
    state.agents().iter().filter_map(|agent| agent.role.clone()).collect()
}

/// The roster keeps the operator's selection across a poll by hash_id, even when the
/// selected Dispatch finishes and moves among the finished ones.
#[test]
fn a_poll_keeps_the_selected_dispatch_selected_after_it_settles_and_moves() {
    let fx = fixture();
    let mut state = fx.state();
    assert_eq!(roles(&state), ["oat-meta", "worker", "reviewer"], "running first, in launch order");
    select(&mut state, "worker");
    let hash = state.selected_agent().unwrap().hash_id.clone();

    fx.log
        .record(&entry(OPEN_RUN, Some("dispatch-1"), Some("worker"), events::AGENT_EXIT,
            serde_json::json!({"outcome": "failed"})))
        .unwrap();
    state.refresh(fx.snapshot(OPEN_RUN));

    let selected = state.selected_agent().unwrap();
    assert_eq!(selected.hash_id, hash);
    assert_eq!(selected.state(), "exited");
    assert_eq!(selected.outcome.as_deref(), Some("failed"));
    assert_eq!(roles(&state), ["oat-meta", "worker", "reviewer"], "the newest finished reads first");
}

#[test]
fn a_poll_that_no_longer_lists_the_selected_dispatch_falls_back_to_every_agent() {
    let fx = fixture();
    let mut state = fx.state();
    select(&mut state, "worker");
    let snapshot = fx.snapshot(OPEN_RUN);
    let others: Vec<AgentRow> = snapshot
        .agents()
        .into_iter()
        .filter(|agent| agent.role.as_deref() != Some("worker"))
        .collect();
    state.refresh_rows(others, snapshot.events);
    assert!(state.selected_agent().is_none());
    assert_eq!(state.tab(), Tab::Timeline);
}

/// Finished Dispatches read newest first by when they were last seen; running ones keep
/// launch order above them.
#[test]
fn finished_dispatches_sort_newest_first_below_the_running_ones() {
    let row = |name: &str, entered: &str, exited: Option<&str>| AgentRow {
        hash_id: name.to_string(),
        role: Some(name.to_string()),
        entered: Some(entered.to_string()),
        exited: exited.map(str::to_string),
        ..AgentRow::default()
    };
    let mut state = TuiState::empty("run".to_string(), None);
    state.refresh_rows(
        vec![
            row("early-done", "2026-09-26T01:00:00Z", Some("2026-09-26T01:05:00Z")),
            row("running-1", "2026-09-26T01:01:00Z", None),
            row("late-done", "2026-09-26T01:02:00Z", Some("2026-09-26T01:09:00Z")),
            row("running-2", "2026-09-26T01:03:00Z", None),
        ],
        Vec::new(),
    );
    assert_eq!(roles(&state), ["running-1", "running-2", "late-done", "early-done"]);
}

fn bare_run(closed_at: Option<&str>) -> RunRecord {
    RunRecord {
        id: "run-s".to_string(),
        name: "glaze".to_string(),
        repo: "/repos/pottery".to_string(),
        base_branch: "main".to_string(),
        backend: "claude".to_string(),
        created_at: "2026-09-26T01:00:00.000000000Z".to_string(),
        closed_at: closed_at.map(str::to_string),
        plugins: Vec::new(),
        meta_worktree: None,
        meta_dispatch_id: None,
        goal: None,
        role_limits: Default::default(),
        role_settings: Default::default(),
    }
}

fn bare_dispatch(settled: Option<crate::store::Settlement>, released_at: Option<&str>) -> DispatchRecord {
    DispatchRecord {
        id: "dispatch-1".to_string(),
        run_id: "run-s".to_string(),
        role: "worker".to_string(),
        backend: "claude".to_string(),
        worktree: String::new(),
        branch: String::new(),
        created_at: "2026-09-26T01:01:00.000000000Z".to_string(),
        env_id: None,
        image_id: None,
        env_skipped: None,
        settled,
        report: None,
        released_at: released_at.map(str::to_string),
        name: None,
        model: None,
        effort: None,
    }
}

fn exit_row(dispatch: &str, time: &str, outcome: Option<&str>) -> Value {
    let mut row = serde_json::json!({"event": events::AGENT_EXIT, "dispatch_id": dispatch, "time": time});
    if let Some(outcome) = outcome {
        row["outcome"] = Value::String(outcome.to_string());
    }
    row
}

/// EP on where a Dispatch's end comes from: its own exit entry, else its release, else the
/// Run closing, else it has not ended. Its outcome comes from the exit entry, else from its
/// settlement, and only once it has ended.
#[test]
fn a_dispatchs_end_and_outcome_are_taken_from_the_log_then_the_store_then_the_run() {
    use crate::store::Settlement::*;
    let one = |run: &RunRecord, dispatch: &DispatchRecord, events: &[Value]| {
        let rows = model::agent_rows(run, std::slice::from_ref(dispatch), events);
        assert_eq!(rows.len(), 1);
        let row = rows.into_iter().next().unwrap();
        (row.exited, row.outcome)
    };
    let t = |s: &str| Some(s.to_string());
    let open = bare_run(None);
    let closed = bare_run(Some("2026-09-26T03:00:00Z"));

    // Nothing has ended it.
    assert_eq!(one(&open, &bare_dispatch(None, None), &[]), (None, None));
    // Settled, but neither logged nor released: an outcome only shows once it has ended.
    assert_eq!(one(&open, &bare_dispatch(Some(Succeeded), None), &[]), (None, None));
    // Its exit entry wins over the Store, outcome included.
    assert_eq!(
        one(&open, &bare_dispatch(Some(Succeeded), Some("2026-09-26T02:30:00Z")),
            &[exit_row("dispatch-1", "2026-09-26T02:00:00Z", Some("failed"))]),
        (t("2026-09-26T02:00:00Z"), t("failed"))
    );
    // An exit entry without an outcome falls back to the settlement.
    assert_eq!(
        one(&open, &bare_dispatch(Some(Failed), None), &[exit_row("dispatch-1", "2026-09-26T02:00:00Z", None)]),
        (t("2026-09-26T02:00:00Z"), t("failed"))
    );
    // Released without an exit entry.
    assert_eq!(
        one(&open, &bare_dispatch(Some(Succeeded), Some("2026-09-26T02:30:00Z")), &[]),
        (t("2026-09-26T02:30:00Z"), t("succeeded"))
    );
    // Only the Run closing ended it; it never said how it went.
    assert_eq!(one(&closed, &bare_dispatch(None, None), &[]), (t("2026-09-26T03:00:00Z"), None));
    // Another Dispatch's exit is not this one's.
    assert_eq!(
        one(&open, &bare_dispatch(None, None), &[exit_row("dispatch-2", "2026-09-26T02:00:00Z", Some("failed"))]),
        (None, None)
    );
}

#[test]
fn a_dispatch_enters_when_its_log_says_or_else_when_it_was_created() {
    let run = bare_run(None);
    let dispatch = bare_dispatch(None, None);
    let rows = model::agent_rows(&run, std::slice::from_ref(&dispatch), &[]);
    assert_eq!(rows[0].entered.as_deref(), Some("2026-09-26T01:01:00.000000000Z"));
    let enter = serde_json::json!({"event": events::AGENT_ENTER, "dispatch_id": "dispatch-1", "time": "2026-09-26T01:01:30Z"});
    let rows = model::agent_rows(&run, std::slice::from_ref(&dispatch), &[enter]);
    assert_eq!(rows[0].entered.as_deref(), Some("2026-09-26T01:01:30Z"));
    assert_eq!(rows[0].terminal_handle, Some(crate::session::tmux::Tmux::session_name(&rows[0].hash_id)));
}

fn finished(outcome: Option<&str>) -> AgentRow {
    AgentRow {
        hash_id: "worker-0000-glaze".to_string(),
        exited: Some("2026-09-26T02:00:00Z".to_string()),
        outcome: outcome.map(str::to_string),
        ..AgentRow::default()
    }
}

/// EP on a finished Dispatch's outcome as `dispatch settle` writes it (`succeeded`,
/// `failed`) and as a Run closing leaves it (none).
#[test]
fn a_finished_dispatch_shows_a_cross_only_when_it_failed() {
    let state = TuiState::empty("run".to_string(), None);
    let now = Instant::now();
    assert_eq!(state.status_glyph(&finished(Some("succeeded")), now, 0), ("✓", Color::DarkGray));
    assert_eq!(state.status_glyph(&finished(Some("failed")), now, 0), ("✗", Color::Red));
    assert_eq!(state.status_glyph(&finished(Some("error")), now, 0), ("✗", Color::Red));
    assert_eq!(state.status_glyph(&finished(None), now, 0), ("✓", Color::DarkGray));
}

/// EP on a running Dispatch's session (never polled, gone, quiet, busy) and BVA on how long
/// ago its screen last moved against `BUSY_FOR`.
#[test]
fn a_running_dispatch_shows_whether_its_session_is_gone_quiet_or_busy() {
    let mut state = TuiState::empty("run".to_string(), None);
    let agent = AgentRow { hash_id: "worker-0000-glaze".to_string(), ..AgentRow::default() };
    let now = Instant::now() + BUSY_FOR * 2;
    let mut glyph_after = |alive: bool, changed: Option<Duration>| {
        state.sessions.insert(
            agent.hash_id.clone(),
            SessionInfo { alive, last_hash: None, changed_at: changed.map(|ago| now - ago) },
        );
        state.status_glyph(&agent, now, 0)
    };
    let spinning = (spinner_frame(0), Color::Green);
    let quiet = ("●", Color::Green);

    assert_eq!(glyph_after(false, Some(Duration::ZERO)), ("⏸", Color::Yellow), "a gone session outranks a moving screen");
    assert_eq!(glyph_after(true, None), quiet);
    assert_eq!(glyph_after(true, Some(Duration::ZERO)), spinning);
    assert_eq!(glyph_after(true, Some(BUSY_FOR - Duration::from_millis(1))), spinning);
    assert_eq!(glyph_after(true, Some(BUSY_FOR)), quiet);
    assert_eq!(glyph_after(true, Some(BUSY_FOR + Duration::from_millis(1))), quiet);

    let never_polled = TuiState::empty("run".to_string(), None);
    assert_eq!(never_polled.status_glyph(&agent, now, 0), quiet);
}

/// Polling a running Dispatch's session: a screen that moves restarts the busy clock, one
/// that does not leaves it alone, and a session that disappears shows as gone.
#[test]
fn polling_sessions_tracks_a_moving_screen_and_a_session_that_goes_away() {
    let fx = fixture();
    let session = fx.session_of("worker");
    let mut control = RecordingControl::default();
    control.alive.insert(session.clone());
    control.screens.insert(session.clone(), "compiling".to_string());
    let mut state = fx.state();
    let worker = |state: &TuiState| {
        state.agents().iter().find(|a| a.role.as_deref() == Some("worker")).unwrap().clone()
    };

    state.refresh_sessions(&control);
    let first = state.sessions[&worker(&state).hash_id].changed_at.expect("a first screen counts as a change");
    let shown = state.status_glyph(&worker(&state), first, 0);
    assert_eq!(shown, (spinner_frame(0), Color::Green));

    state.refresh_sessions(&control);
    assert_eq!(state.sessions[&worker(&state).hash_id].changed_at, Some(first), "an unchanged screen");

    control.screens.insert(session.clone(), "compiling\ntesting".to_string());
    state.refresh_sessions(&control);
    let second = state.sessions[&worker(&state).hash_id].changed_at.unwrap();
    assert!(second >= first);
    assert_ne!(state.sessions[&worker(&state).hash_id].last_hash, None);

    control.alive.remove(&session);
    state.refresh_sessions(&control);
    assert_eq!(state.status_glyph(&worker(&state), Instant::now(), 0), ("⏸", Color::Yellow));

    // The meta-agent's session was never alive, and a finished Dispatch is never polled.
    let meta = state.agents().iter().find(|a| a.is_meta()).unwrap().clone();
    assert!(!state.sessions[&meta.hash_id].alive);
    let reviewer = state.agents().iter().find(|a| a.role.as_deref() == Some("reviewer")).unwrap().clone();
    assert!(!state.sessions.contains_key(&reviewer.hash_id));
}

/// Only the first `SPINNER_ROWS` running Dispatches have their screens captured each poll;
/// the rest get the cheaper existence check.
#[test]
fn only_the_first_rows_of_a_long_roster_have_their_screens_captured() {
    let rows: Vec<AgentRow> = (0..SPINNER_ROWS + 2)
        .map(|n| AgentRow {
            hash_id: format!("worker-{n:04}-glaze"),
            terminal_handle: Some(format!("session-{n}")),
            entered: Some(format!("2026-09-26T01:{n:02}:00Z")),
            ..AgentRow::default()
        })
        .collect();
    let mut control = RecordingControl::default();
    for row in &rows {
        control.alive.insert(row.terminal_handle.clone().unwrap());
    }
    let mut state = TuiState::empty("run".to_string(), None);
    state.refresh_rows(rows.clone(), Vec::new());
    state.refresh_sessions(&control);
    let captured = rows
        .iter()
        .filter(|row| state.sessions[&row.hash_id].changed_at.is_some())
        .count();
    assert_eq!(captured, SPINNER_ROWS);
    assert!(rows.iter().all(|row| state.sessions[&row.hash_id].alive));
}

// --- Status synchronization: what the picker reads from the log ---------------------------

fn row(event: &str, extra: Value) -> Value {
    let mut row = serde_json::json!({"event": event, "time": "2026-09-26T01:00:00Z"});
    if let (Some(row), Value::Object(extra)) = (row.as_object_mut(), extra) {
        row.extend(extra);
    }
    row
}

/// EP over the sequences that open and retire a question to a person.
#[test]
fn the_open_question_is_the_last_one_asked_and_not_yet_answered_or_closed() {
    use serde_json::json;
    let ask = |message: &str| row(events::NEEDS_HUMAN, json!({"message": message}));
    let answer = row(events::HUMAN_ANSWER, Value::Null);
    let close = row(events::RUN_CLOSED, Value::Null);
    let note = row(events::NOTE, json!({"message": "not a question"}));

    assert_eq!(model::open_question(&[]), None);
    assert_eq!(model::open_question(std::slice::from_ref(&note)), None);
    assert_eq!(model::open_question(&[ask("which glaze?")]).as_deref(), Some("which glaze?"));
    assert_eq!(model::open_question(&[ask("which glaze?"), note.clone()]).as_deref(), Some("which glaze?"));
    assert_eq!(model::open_question(&[ask("which glaze?"), answer.clone()]), None);
    assert_eq!(model::open_question(&[ask("which glaze?"), close]), None);
    assert_eq!(
        model::open_question(&[ask("first"), answer, ask("second")]).as_deref(),
        Some("second")
    );
    assert_eq!(model::open_question(&[ask("first"), ask("second")]).as_deref(), Some("second"));
    assert_eq!(
        model::open_question(&[row(events::NEEDS_HUMAN, Value::Null)]).as_deref(),
        Some("no question recorded")
    );
    assert_eq!(model::open_question(&[ask("")]).as_deref(), Some("no question recorded"));
}

#[test]
fn where_a_run_executes_is_its_latest_exec_profile_entry() {
    use serde_json::json;
    let pod = |profile: Value| row(events::EXEC_PROFILE_SELECTED, json!({"profile": profile}));
    let host = row(events::EXEC_PROFILE_NONE, Value::Null);
    assert_eq!(model::run_exec(&[]), "");
    assert_eq!(model::run_exec(&[row(events::NOTE, Value::Null)]), "");
    assert_eq!(model::run_exec(&[pod(json!("gb10"))]), "pod:gb10");
    assert_eq!(model::run_exec(&[pod(json!("gb10")), host.clone()]), "host");
    assert_eq!(model::run_exec(&[host, pod(json!("gb10"))]), "pod:gb10");
    // A selection that names no profile says nothing; an earlier one still stands.
    assert_eq!(model::run_exec(&[pod(json!("gb10")), pod(Value::Null)]), "pod:gb10");
}

/// BVA at each unit's edge.
#[test]
fn spans_switch_units_exactly_at_each_boundary() {
    for (seconds, expected) in [
        (-5, "0s"),
        (0, "0s"),
        (59, "59s"),
        (60, "1m00s"),
        (61, "1m01s"),
        (3_599, "59m59s"),
        (3_600, "1h00m"),
        (86_399, "23h59m"),
        (86_400, "1d0h"),
        (90_000, "1d1h"),
    ] {
        assert_eq!(model::human_span(seconds), expected, "{seconds}s");
    }
}

#[test]
fn a_dispatchs_running_time_never_goes_negative_and_needs_a_readable_start() {
    let agent = |entered: Option<&str>, exited: Option<&str>| AgentRow {
        entered: entered.map(str::to_string),
        exited: exited.map(str::to_string),
        ..AgentRow::default()
    };
    assert_eq!(agent(Some("2026-09-26T01:00:00Z"), Some("2026-09-26T01:01:30Z")).seconds(), Some(90));
    assert_eq!(agent(Some("2026-09-26T01:00:00Z"), Some("2026-09-26T00:59:00Z")).seconds(), Some(0));
    assert_eq!(agent(None, Some("2026-09-26T01:00:00Z")).seconds(), None);
    assert_eq!(agent(Some("yesterday"), None).seconds(), None);
    assert_eq!(agent(Some("2026-09-26T01:00:00Z"), Some("later")).seconds(), None);
    assert!(agent(Some("2026-09-26T01:00:00Z"), None).seconds().unwrap() > 0);
}

#[test]
fn a_closed_runs_length_is_first_to_last_entry_and_its_folder_names_it() {
    let summary = |repo: Option<&str>| model::RunSummary {
        repo: repo.map(str::to_string),
        started: "2026-09-26T01:00:00Z".to_string(),
        last: "2026-09-26T03:30:00Z".to_string(),
        open: false,
        ..model::RunSummary::default()
    };
    assert_eq!(summary(None).seconds(), Some(9_000));
    assert_eq!(summary(Some("/repos/pottery")).repo_name(), Some("pottery"));
    assert_eq!(summary(Some("/repos/pottery/")).repo_name(), Some("pottery"));
    assert_eq!(summary(Some("pottery")).repo_name(), Some("pottery"));
    assert_eq!(summary(Some("/")).repo_name(), None);
    assert_eq!(summary(Some("")).repo_name(), None);
}

#[test]
fn the_picker_summary_of_a_run_matches_its_store_and_log() {
    let fx = fixture();
    let open = fx.snapshot(OPEN_RUN).summary();
    assert_eq!(open.goal.as_deref(), Some("Glaze every pot"), "first non-empty line, heading marks dropped");
    assert_eq!(open.question.as_deref(), Some("which glaze?"));
    assert_eq!((open.agents, open.active), (3, 2));
    assert!(open.running());
    assert_eq!(open.exec, "pod:gb10");
    assert_eq!(open.repo_name(), Some("pottery"));

    let closed = fx.snapshot(CLOSED_RUN).summary();
    assert!(!closed.running());
    assert_eq!(closed.exec, "host");
    assert_eq!(closed.question, None);
    assert_eq!(Some(closed.last.clone()), fx.snapshot(CLOSED_RUN).run.closed_at, "a closed Run ends when it closed");
}

/// EP on what a Dispatch was launched as and where it ran.
#[test]
fn a_dispatch_names_its_model_or_backend_and_where_its_commands_ran() {
    let agent = |backend: Option<&str>, model: Option<&str>, effort: Option<&str>| AgentRow {
        agent: backend.map(str::to_string),
        model: model.map(str::to_string),
        effort: effort.map(str::to_string),
        ..AgentRow::default()
    };
    assert_eq!(agent(Some("codex"), Some("gpt-5.5"), Some("high")).launched_as(), "gpt-5.5 high");
    assert_eq!(agent(Some("codex"), Some("gpt-5.5"), None).launched_as(), "gpt-5.5");
    assert_eq!(agent(Some("claude"), None, Some("high")).launched_as(), "claude high");
    assert_eq!(agent(Some("claude"), None, None).launched_as(), "claude");
    assert_eq!(agent(None, None, Some("high")).launched_as(), "");

    let exec = |env_id: Option<&str>, skipped: Option<&str>| AgentRow {
        env_id: env_id.map(str::to_string),
        env_skipped: skipped.map(str::to_string),
        ..AgentRow::default()
    };
    assert_eq!(exec(Some("oat-env-1"), None).exec(), "pod:oat-env-1");
    assert_eq!(exec(None, Some("no profile")).exec(), "HOST (no pod)");
    assert_eq!(exec(None, None).exec(), "");
}

// --- Round 2 (Group 43): the shared screen text, and behaviours the first round's ----------
// --- mutation run showed no test held ------------------------------------------------------

use super::text;

fn texts(spans: &[Span<'_>]) -> String {
    spans.iter().map(|span| span.content.as_ref()).collect()
}

fn line_text(line: &Line<'_>) -> String {
    texts(&line.spans)
}

/// `local_time` is the only clock-dependent conversion; `%s` (seconds since the epoch) reads
/// the same in every time zone, so the instant it chose can be checked anywhere.
#[test]
fn local_time_converts_the_instant_it_was_given_and_nothing_else() {
    assert_eq!(model::local_time(Some(1_758_505_260_000), None, "%s").as_deref(), Some("1758505260"));
    assert_eq!(
        model::local_time(None, Some("2025-09-22T01:41:00Z"), "%s").as_deref(),
        Some("1758505260")
    );
    assert_eq!(
        model::local_time(Some(0), Some("2025-09-22T01:41:00Z"), "%s").as_deref(),
        Some("0"),
        "epoch milliseconds win over text"
    );
    assert_eq!(model::local_time(None, Some("not a time"), "%s"), None);
    assert_eq!(model::local_time(None, None, "%s"), None);
    let offset = model::local_offset();
    let bytes = offset.as_bytes();
    assert_eq!(offset.len(), 6, "{offset}");
    assert!(matches!(bytes[0], b'+' | b'-') && bytes[3] == b':', "{offset}");
}

#[test]
fn only_the_meta_agent_is_the_meta_agent() {
    let role = |name: Option<&str>| AgentRow { role: name.map(str::to_string), ..AgentRow::default() };
    assert!(role(Some("oat-meta")).is_meta());
    assert!(role(Some("meta")).is_meta());
    assert!(!role(Some("worker")).is_meta());
    assert!(!role(Some("oat-console")).is_meta());
    assert!(!role(None).is_meta());
}

/// An empty worktree or branch in the Store is "none", not a blank value the roster prints.
#[test]
fn an_empty_branch_worktree_or_backend_reads_as_none() {
    let run = bare_run(None);
    let mut dispatch = bare_dispatch(None, None);
    let rows = model::agent_rows(&run, std::slice::from_ref(&dispatch), &[]);
    assert_eq!((rows[0].branch.as_deref(), rows[0].worktree.as_deref()), (None, None));
    dispatch.branch = "oat/glaze/worker".to_string();
    dispatch.worktree = "/repos/pottery.oat-glaze-worker".to_string();
    dispatch.backend = String::new();
    let rows = model::agent_rows(&run, std::slice::from_ref(&dispatch), &[]);
    assert_eq!(rows[0].branch.as_deref(), Some("oat/glaze/worker"));
    assert_eq!(rows[0].worktree.as_deref(), Some("/repos/pottery.oat-glaze-worker"));
    assert_eq!(rows[0].agent, None);
}

/// A poll that finds the same agent on the same live session leaves its page alone: an
/// operator typing into it keeps typing.
#[test]
fn a_poll_that_changes_nothing_leaves_the_page_and_its_typing_alone() {
    let fx = fixture();
    let session = fx.session_of("worker");
    let mut control = RecordingControl::default();
    control.alive.insert(session.clone());
    control.screens.insert(session, "$ cargo test".to_string());
    let mut state = fx.state();
    select(&mut state, "worker");
    state.sync_page(&control);
    state.on_key_with(key(KeyCode::Enter), &control);
    assert!(state.typing());
    state.sync_page(&control);
    state.refresh_sessions(&control);
    assert!(state.typing(), "nothing changed, so nothing was rebuilt");
}

/// Moving to another agent opens its page on its newest lines, whatever the last one was
/// scrolled to.
#[test]
fn moving_to_another_agent_opens_its_page_on_the_newest_lines() {
    let fx = fixture();
    let control = RecordingControl::default();
    let mut state = fx.state();
    arrow_to(&mut state, &control, "reviewer");
    assert_eq!(state.tab(), Tab::Log);
    state.set_detail_total(100);
    state.on_key_with(key(KeyCode::PageUp), &control);
    assert!(!state.detail_following());
    arrow_to(&mut state, &control, "worker");
    assert!(state.detail_following(), "a new page starts at its newest line");
    assert_eq!(state.detail_start(), 90);
}

/// The diff tab follows the selection: moving to another live agent shows that agent's diff,
/// and a poll picks up a diff that changed.
#[test]
fn the_diff_tab_follows_the_selected_agent_and_each_poll() {
    let fx = fixture();
    let mut control = RecordingControl::default();
    control.alive.insert(fx.session_of("worker"));
    control.alive.insert(fx.session_of("oat-meta"));
    control.diffs.insert("/repos/pottery.oat-glaze-worker".to_string(), "+worker line".to_string());
    control.diffs.insert("/repos/pottery.oat-glaze-meta".to_string(), "+meta line".to_string());
    let mut state = fx.state();
    arrow_to(&mut state, &control, "worker");
    state.on_key_with(key(KeyCode::Right), &control);
    assert_eq!(state.tab(), Tab::Diff);
    assert_eq!(state.diff.as_ref().map(|d| d.text.as_str()), Some("+worker line"));

    arrow_to(&mut state, &control, "oat-meta");
    assert_eq!(state.tab(), Tab::Diff);
    assert_eq!(state.diff.as_ref().map(|d| d.text.as_str()), Some("+meta line"));

    control.diffs.insert("/repos/pottery.oat-glaze-meta".to_string(), "+meta line\n+another".to_string());
    state.refresh_sessions(&control);
    assert_eq!(state.diff.as_ref().map(|d| d.added), Some(2), "the poll re-read the diff");
}

/// `g` and `G` on the log tab: the top leaves follow, the end rejoins it.
#[test]
fn g_and_shift_g_go_to_the_top_and_the_newest_line_of_the_log() {
    let fx = fixture();
    let control = RecordingControl::default();
    let mut state = fx.state();
    arrow_to(&mut state, &control, "reviewer");
    state.set_detail_total(50);
    state.on_key_with(key(KeyCode::Char('g')), &control);
    assert!(!state.detail_following());
    assert_eq!(state.detail_start(), 0);
    state.on_key_with(key(KeyCode::Char('G')), &control);
    assert!(state.detail_following());
    assert_eq!(state.detail_start(), 40);
}

/// `g` on the live tab reads back from the first line of the session's history; `G` goes
/// back to the live screen.
#[test]
fn g_and_shift_g_on_the_live_tab_read_back_from_the_top_and_return_to_live() {
    let fx = fixture();
    let session = fx.session_of("worker");
    let mut control = RecordingControl::default();
    control.alive.insert(session.clone());
    let history: Vec<String> = (1..=50).map(|n| format!("line {n}")).collect();
    control.screens.insert(session, history.join("\n"));
    let mut state = fx.state();
    arrow_to(&mut state, &control, "worker");
    assert_eq!(state.tab(), Tab::Live);

    state.on_key_with(key(KeyCode::Char('g')), &control);
    let preview = state.preview.as_ref().unwrap();
    assert!(preview.scrolling());
    assert_eq!(preview.scroll_position().map(|(first, _)| first), Some(1), "the first line");

    state.on_key_with(key(KeyCode::Char('G')), &control);
    assert!(!state.preview.as_ref().unwrap().scrolling(), "back on the live screen");
}

// --- tui/text.rs --------------------------------------------------------------------------

/// BVA on the spinner's 120 ms frames and its ten-frame cycle; a clock before the epoch shows
/// the first frame.
#[test]
fn the_spinner_advances_every_120_ms_and_wraps_after_ten_frames() {
    use text::{spinner_frame, SPINNER};
    assert_eq!(spinner_frame(0), SPINNER[0]);
    assert_eq!(spinner_frame(119), SPINNER[0]);
    assert_eq!(spinner_frame(120), SPINNER[1]);
    assert_eq!(spinner_frame(1_199), SPINNER[9]);
    assert_eq!(spinner_frame(1_200), SPINNER[0]);
    assert_eq!(spinner_frame(-500), SPINNER[0]);
}

#[test]
fn a_session_reads_as_its_model_without_the_vendor_prefix_then_its_effort() {
    let session = |model: Option<&str>, effort: Option<&str>| transcript::Session {
        model: model.map(str::to_string),
        effort: effort.map(str::to_string),
        ..transcript::Session::default()
    };
    assert_eq!(text::model_and_effort(&session(Some("claude-opus-5-5"), Some("high"))), "opus-5-5 high");
    assert_eq!(text::model_and_effort(&session(Some("gpt-5.5"), None)), "gpt-5.5");
    assert_eq!(text::model_and_effort(&session(None, Some("high"))), "", "an effort alone says nothing");
}

/// EP over a finished Dispatch's outcome, and a running one.
#[test]
fn a_dispatchs_status_column_says_how_and_when_it_ended() {
    let running = AgentRow { entered: Some("2026-09-26T01:00:00Z".into()), ..AgentRow::default() };
    assert_eq!(text::agent_status(&running), "running");
    assert_eq!(text::status_color(&running), Color::White);
    let ended = |outcome: Option<&str>| AgentRow {
        exited: Some("2026-09-26T02:00:00Z".into()),
        outcome: outcome.map(str::to_string),
        ..AgentRow::default()
    };
    let clock = model::local_time(None, Some("2026-09-26T02:00:00Z"), "%H:%M").unwrap();
    assert_eq!(text::agent_status(&ended(Some("failed"))), format!("failed at {clock}"));
    assert_eq!(text::agent_status(&ended(None)), format!("exited at {clock}"));
    assert_eq!(text::status_color(&ended(Some("failed"))), Color::Red);
    assert_eq!(text::status_color(&ended(Some("succeeded"))), Color::DarkGray);
    assert_eq!(text::status_color(&ended(None)), Color::DarkGray);
    assert_eq!(text::last_seen(&ended(None)), "2026-09-26T02:00:00Z");
    assert_eq!(text::last_seen(&running), "2026-09-26T01:00:00Z");
    assert_eq!(text::last_seen(&AgentRow::default()), "");
}

/// EP over the events whose glyph the code calls out, and an event it does not know.
#[test]
fn each_kind_of_event_has_its_own_mark_and_an_unknown_one_is_quiet() {
    assert_eq!(text::event_glyph(events::AGENT_ENTER), ("▸", Color::Green));
    assert_eq!(text::event_glyph(events::AGENT_EXIT), ("✓", Color::Blue));
    assert_eq!(text::event_glyph(events::NEEDS_HUMAN), (text::WAITING_MARK, Color::Yellow));
    assert_eq!(text::event_glyph(events::ENV_SKIPPED), ("!", Color::Red), "never scrolled past");
    assert_eq!(text::event_glyph(events::BLOCKER), ("!", Color::Red));
    assert_eq!(text::event_glyph(events::ENV_CREATED), text::event_glyph(events::ENV_READY));
    assert_eq!(text::event_glyph(events::ENV_DESTROYED), text::event_glyph(events::ENV_REAPED));
    assert_eq!(text::event_glyph("an-event-from-a-newer-version"), ("·", Color::Gray));
}

/// EP over the events with their own summary, and the free text every event may carry: only
/// its first line.
#[test]
fn each_timeline_row_summarises_its_event_on_one_line() {
    let row = |value: Value| text::event_detail(&value);
    use serde_json::json;
    assert_eq!(row(json!({"event": "agent_enter", "role": "worker", "backend": "codex"})), "worker (codex)");
    assert_eq!(row(json!({"event": "agent_exit", "outcome": "failed"})), "failed");
    assert_eq!(row(json!({"event": "inbox_message", "kind": "question"})), "question");
    assert_eq!(row(json!({"event": "exec_profile_selected", "profile": "gb10"})), "pod:gb10");
    assert_eq!(row(json!({"event": "exec_profile_none"})), "host");
    assert_eq!(row(json!({"event": "env_skipped", "reason": "no profile"})), "HOST (no pod) no profile");
    assert_eq!(row(json!({"event": "run_created", "big_plan": "Glaze every pot\nThen fire"})), "Glaze every pot");
    assert_eq!(row(json!({"event": "note", "message": "first line\nsecond line"})), "first line");
    assert_eq!(row(json!({"event": "note"})), "");
    assert_eq!(text::short_image("sha256:0123456789abcdef"), "0123456789ab");
    assert_eq!(text::short_image("abc"), "abc");
}

#[test]
fn markdown_shows_code_and_bold_as_emphasis_and_leaves_unclosed_markers_alone() {
    let base = Style::new();
    let spans = text::markdown_inline("run `cargo test` and **then** ship", base);
    let words: Vec<&str> = spans.iter().map(|s| s.content.as_ref()).collect();
    assert_eq!(words, ["run ", "cargo test", " and ", "then", " ship"]);
    assert_eq!(spans[1].style.fg, Some(Color::Cyan));
    assert!(spans[3].style.add_modifier.contains(Modifier::BOLD));
    assert_eq!(texts(&text::markdown_inline("a `b and **c", base)), "a `b and **c");
    assert!(text::markdown_inline("", base).is_empty());
}

/// EP over the block forms: heading, quote, bullets of both kinds, indentation, a fence and
/// what sits inside it, a blank line.
#[test]
fn markdown_blocks_keep_the_authors_lines_and_mark_their_form() {
    let base = Style::new();
    let block = text::markdown_block("## Plan\n> quoted\n- one\n  * two\n\n```\n# not a heading\n```", base);
    let lines: Vec<String> = block.iter().map(|spans| texts(spans)).collect();
    assert_eq!(lines, ["Plan", "> quoted", "• one", "  • two", "", "```", "# not a heading", "```"]);
    assert!(block[0][0].style.add_modifier.contains(Modifier::BOLD | Modifier::UNDERLINED));
    assert_eq!(block[6][0].style.fg, Some(Color::Cyan), "inside a fence is code");
}

/// In Markdown a `#` starts a heading only when a space follows it. An agent's line that
/// begins with an issue number — `#10 needs a retest` — loses its `#` and is shown as a
/// heading.
#[test]
#[ignore = "bug: a line starting with #<number> is shown as a heading and loses its #"]
fn a_line_starting_with_an_issue_number_is_not_a_heading() {
    let block = text::markdown_block("#10 needs a retest", Style::new());
    assert_eq!(texts(&block[0]), "#10 needs a retest");
}

/// BVA on the width below which wrapping is skipped, and the shape of a wrapped line: broken
/// at spaces, continuations indented two columns, each word keeping its style.
#[test]
fn lines_wrap_at_spaces_with_continuations_indented() {
    let bold = Style::new().add_modifier(Modifier::BOLD);
    let line = || Line::from(vec![Span::raw("glaze the "), Span::styled("bowls and vases", bold)]);
    assert_eq!(text::wrap_lines(vec![line()], 7).len(), 1, "under 8 columns nothing wraps");
    let wrapped = text::wrap_lines(vec![line()], 12);
    let shown: Vec<String> = wrapped.iter().map(line_text).collect();
    assert_eq!(shown, ["glaze the ", "  bowls and ", "  vases"]);
    assert!(wrapped[1].spans.iter().filter(|s| s.content.trim() == "bowls").all(|s| s.style == bold));
    assert_eq!(text::wrap_lines(vec![line()], 80).len(), 1);
}

/// The log tab draws each wrapped line as it is, cut at the pane's edge. `wrap_lines` counts
/// characters, not terminal columns, and never breaks a word; a CJK character takes two
/// columns and a CJK sentence has no spaces, so an agent's reply in Chinese runs past the
/// pane and its end is never shown.
#[test]
#[ignore = "bug: the log tab cuts off text wider than the pane, such as a CJK reply"]
fn every_wrapped_line_fits_the_pane_and_no_text_is_lost() {
    use unicode_width::UnicodeWidthStr;
    let reply = "先把所有的碗上釉，再把花瓶放進窯裡燒，最後檢查每一件作品有沒有裂痕。";
    let wrapped = text::wrap_lines(vec![Line::from(reply)], 20);
    for line in &wrapped {
        let shown = line_text(line);
        assert!(shown.width() <= 20, "{:?} is {} columns", shown, shown.width());
    }
    let joined: String = wrapped.iter().map(line_text).collect::<String>().replace(' ', "");
    assert_eq!(joined, reply);
}

fn transcript_row(kind: transcript::RowKind, text: &str) -> transcript::Row {
    transcript::Row { time: "2026-09-26T01:00:00Z".to_string(), kind, text: text.to_string() }
}

/// EP over the row kinds, and a message of several lines, which starts under its label.
#[test]
fn each_transcript_row_is_labelled_and_a_long_message_starts_under_its_label() {
    use transcript::RowKind::*;
    let lines = text::transcript_lines(&[
        transcript_row(Prompt, "Glaze every pot"),
        transcript_row(Text, "On it"),
        transcript_row(Thinking, "bowls first"),
        transcript_row(Tool, "Bash ls"),
        transcript_row(Result, "bowl.stl"),
        transcript_row(You, "use celadon"),
        transcript_row(Text, "Done:\n- bowls\n- vases"),
    ]);
    let shown: Vec<String> = lines.iter().map(line_text).collect();
    let label = |n: usize| shown[n][text::STAMP_COLUMN..].split_whitespace().next().unwrap_or("").to_string();
    let labels: Vec<String> = (0..6).map(label).collect();
    assert_eq!(labels, ["prompt", "say", "think", "tool", "result", "you"]);
    assert!(shown[6].ends_with("⤵"), "{:?}", shown[6]);
    assert_eq!(&shown[7..], ["  Done:", "  • bowls", "  • vases"]);
}

fn live_session(doing: transcript::Doing, silent_ms: i64, context: Option<u64>, model: Option<&str>) -> (transcript::Session, i64) {
    let at = 1_000_000_000;
    (
        transcript::Session {
            pulse: Some(transcript::Pulse { at, doing }),
            context,
            model: model.map(str::to_string),
            ..transcript::Session::default()
        },
        at + silent_ms,
    )
}

/// EP over what the live view says under a running agent: inside a tool, between turns,
/// stalled, overrunning; and for a finished one, only how full its context was.
#[test]
fn the_pulse_line_says_what_a_live_agent_is_doing_and_for_how_long() {
    use transcript::Doing;
    let say = |session: &transcript::Session, live: bool, now: i64| texts(&text::pulse_spans(Some(session), live, now));
    let (tool, now) = live_session(Doing::Tool("Bash".into()), 5_000, None, None);
    assert!(say(&tool, true, now).ends_with("live Bash 5s ]"), "{}", say(&tool, true, now));
    let (turn, now) = live_session(Doing::Turn, 30_000, None, None);
    assert!(say(&turn, true, now).ends_with("live working 30s ]"), "{}", say(&turn, true, now));
    let (stalled, now) = live_session(Doing::Turn, 120_000, None, None);
    assert!(say(&stalled, true, now).ends_with("[ · stalled 2m00s ]"), "{}", say(&stalled, true, now));
    let (overrun, now) = live_session(Doing::Tool("Bash".into()), 1_500_000, None, None);
    let spans = text::pulse_spans(Some(&overrun), true, now);
    assert!(texts(&spans).contains("overrun Bash 25m00s"), "{}", texts(&spans));
    assert_eq!(spans[2].style.fg, Some(Color::Yellow));

    let (done, now) = live_session(Doing::Turn, 0, Some(500_000), Some("claude-opus-5-5"));
    assert!(say(&done, false, now).ends_with("[ ✓ done ctx 50% ]"), "{}", say(&done, false, now));
    let (quiet, now) = live_session(Doing::Turn, 0, None, None);
    assert!(text::pulse_spans(Some(&quiet), false, now).is_empty(), "finished and nothing to say");
    assert!(text::pulse_spans(None, true, 0).is_empty());
}

/// BVA on the context share's two warning levels, 75% and 90%.
#[test]
fn a_context_nearly_full_turns_the_pulse_yellow_at_75_percent_and_red_at_90() {
    use transcript::Doing;
    let colour = |context: u64| {
        let (session, now) = live_session(Doing::Turn, 1_000, Some(context), Some("claude-opus-5-5"));
        text::pulse_spans(Some(&session), true, now)[2].style.fg
    };
    assert_eq!(colour(749_999), Some(Color::Cyan));
    assert_eq!(colour(750_000), Some(Color::Yellow));
    assert_eq!(colour(899_999), Some(Color::Yellow));
    assert_eq!(colour(900_000), Some(Color::Red));
}
