// SPDX-License-Identifier: MIT
// Copyright (c) 2026 oat-agents contributors

//! `oat-agents log`: recording into a Run's workflow log and reading it back as an observer
//! does — `show` with its filters and limit, `agents`, and `runs`.

use clap::Parser;
use oat_agents::environment::TestEnvironment;
use oat_agents::error::{codes, to_failure};
use oat_agents::event_log::{events, EventLog, LogEntry};
use oat_agents::role::memory::InMemoryCatalogBuilder;
use oat_agents::store::{RunRecord, Store};
use oat_agents::{execute, Cli};
use serde_json::{json, Value};
use std::path::PathBuf;

/// A machine with a state directory and nothing else: the Store and the log beside it.
struct World {
    dir: tempfile::TempDir,
}

impl World {
    fn new() -> Self {
        Self { dir: tempfile::tempdir().unwrap() }
    }

    fn state(&self) -> PathBuf {
        self.dir.path().join("state")
    }

    fn env(&self) -> TestEnvironment {
        TestEnvironment::new(self.dir.path().join("home"))
            .with_var("OAT_AGENTS_STATE_DIR", self.state().display().to_string())
            .with_var("OAT_AGENTS_LOG_DIR", self.state().join("log").display().to_string())
    }

    fn store(&self) -> Store {
        Store::for_root(self.state().join("runs"))
    }

    fn log(&self) -> EventLog {
        EventLog::for_dir(Some(self.state().join("log")))
    }

    fn run(&self, id: &str, repo: &str, closed: bool) {
        self.store()
            .create_run(&RunRecord {
                id: id.to_string(),
                name: "glaze".to_string(),
                repo: repo.to_string(),
                base_branch: "main".to_string(),
                backend: "claude".to_string(),
                created_at: "2026-09-26T01:00:00.000000000Z".to_string(),
                closed_at: closed.then(|| "2026-09-26T05:00:00.000000000Z".to_string()),
                plugins: Vec::new(),
                meta_worktree: None,
                meta_dispatch_id: None,
                goal: None,
                role_limits: Default::default(),
                role_settings: Default::default(),
            })
            .unwrap();
    }

    /// Appends an entry at a fixed time, in `now_iso`'s format.
    fn at(&self, run: &str, time: &str, event: &str, agent: Option<&str>) {
        self.log()
            .record(&LogEntry {
                timestamp: format!("2026-09-26T{time}.000000000Z"),
                run_id: run.to_string(),
                dispatch_id: None,
                agent: agent.map(str::to_string),
                event: event.to_string(),
                details: None,
            })
            .unwrap();
    }

    fn oat(&self, args: &[&str]) -> anyhow::Result<Value> {
        self.oat_in(&self.env(), args)
    }

    fn oat_in(&self, env: &TestEnvironment, args: &[&str]) -> anyhow::Result<Value> {
        let mut full = vec!["oat-agents"];
        full.extend_from_slice(args);
        execute(Cli::try_parse_from(full).unwrap(), env, &InMemoryCatalogBuilder::new().build())
    }
}

fn events_of(shown: &Value) -> Vec<String> {
    shown["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["event"].as_str().unwrap().to_string())
        .collect()
}

/// A Run of five entries a minute apart: the meta-agent's, a worker's and a reviewer's.
fn five_entries(world: &World) {
    world.run("run-1", "/repos/pottery", false);
    world.at("run-1", "01:00:00", events::RUN_CREATED, None);
    world.at("run-1", "01:01:00", events::AGENT_ENTER, Some("worker"));
    world.at("run-1", "01:02:00", events::DECISION, Some("oat-meta"));
    world.at("run-1", "01:03:00", events::AGENT_ENTER, Some("reviewer"));
    world.at("run-1", "01:04:00", events::AGENT_EXIT, Some("worker"));
}

// --- log record --------------------------------------------------------------------------

/// EP over `--event`: each accepted spelling and the name it is stored under.
#[test]
fn log_record_stores_each_accepted_event_under_its_canonical_name() {
    let world = World::new();
    world.run("run-1", "/repos/pottery", false);
    let accepted = [
        ("decision", events::DECISION),
        ("delegation", events::DELEGATION),
        ("review-result", events::REVIEW_RESULT),
        ("retry", events::RETRY),
        ("blocker", events::BLOCKER),
        ("note", events::NOTE),
        ("agent-exit", events::AGENT_EXIT),
        ("needs-human", events::NEEDS_HUMAN),
        ("answered", events::HUMAN_ANSWER),
    ];
    for (spelling, _) in accepted {
        let out = world.oat(&["log", "record", "--run", "run-1", "--event", spelling]).unwrap();
        assert_eq!(out, json!({"run_id": "run-1", "event": spelling}));
    }
    let stored: Vec<String> = world.log().read_run("run-1").unwrap().into_iter().map(|e| e.event).collect();
    let expected: Vec<&str> = accepted.iter().map(|(_, name)| *name).collect();
    assert_eq!(stored, expected);
}

/// EP: events the CLI writes itself, canonical names given in place of their spellings,
/// a different case, and nothing at all, are all refused, and nothing is written.
#[test]
fn log_record_refuses_any_other_event_and_writes_nothing() {
    let world = World::new();
    world.run("run-1", "/repos/pottery", false);
    for event in ["run_created", "agent_enter", "needs_human", "human_answer", "Decision", ""] {
        let error = world.oat(&["log", "record", "--run", "run-1", "--event", event]).unwrap_err();
        let failure = to_failure(&error);
        assert_eq!(failure.code, codes::INVALID_CLI_ARGUMENTS, "{event:?}");
        assert!(failure.message.contains("decision, delegation"), "{}", failure.message);
    }
    assert!(world.log().read_run("run-1").unwrap().is_empty());
}

#[test]
fn log_record_keeps_the_message_dispatch_and_agent_it_was_given() {
    let world = World::new();
    world.run("run-1", "/repos/pottery", false);
    world
        .oat(&[
            "log", "record", "--run", "run-1", "--event", "needs-human", "--dispatch", "dispatch-0",
            "--agent", "oat-meta", "--message", "which glaze?\nceladon or tenmoku",
        ])
        .unwrap();
    world.oat(&["log", "record", "--run", "run-1", "--event", "note"]).unwrap();

    let entries = world.log().read_run("run-1").unwrap();
    assert_eq!(entries[0].dispatch_id.as_deref(), Some("dispatch-0"));
    assert_eq!(entries[0].agent.as_deref(), Some("oat-meta"));
    assert_eq!(entries[0].details, Some(json!({"message": "which glaze?\nceladon or tenmoku"})));
    assert!(oat_agents::event_log::epoch_millis(&entries[0].timestamp).is_some());
    assert_eq!(entries[1].details, None, "no message, no details");
    assert_eq!(entries[1].agent, None);
}

/// EP on which Run a command means: `--run`, else `OAT_RUN_ID`, else the Run updated last,
/// else none.
#[test]
fn the_run_is_the_flag_then_the_environment_then_the_latest_then_an_error() {
    let world = World::new();
    let error = world.oat(&["log", "record", "--event", "note"]).unwrap_err();
    assert_eq!(to_failure(&error).code, codes::RUN_NOT_BOUND);

    world.run("run-old", "/repos/pottery", false);
    std::thread::sleep(std::time::Duration::from_millis(50));
    world.run("run-new", "/repos/pottery", false);
    let latest = world.oat(&["log", "record", "--event", "note"]).unwrap();
    assert_eq!(latest["run_id"], "run-new");

    let bound = world.env().with_var("OAT_RUN_ID", "run-old");
    let from_env = world.oat_in(&bound, &["log", "record", "--event", "note"]).unwrap();
    assert_eq!(from_env["run_id"], "run-old");

    let flagged = world.oat_in(&bound, &["log", "record", "--run", "run-new", "--event", "note"]).unwrap();
    assert_eq!(flagged["run_id"], "run-new");
}

// --- log show ----------------------------------------------------------------------------

#[test]
fn log_show_reads_every_entry_in_order_and_an_unlogged_run_as_empty() {
    let world = World::new();
    five_entries(&world);
    world.run("run-quiet", "/repos/pottery", false);
    let shown = world.oat(&["log", "show", "--run", "run-1"]).unwrap();
    assert_eq!(shown["run_id"], "run-1");
    assert_eq!(
        events_of(&shown),
        ["run_created", "agent_enter", "decision", "agent_enter", "agent_exit"]
    );
    let quiet = world.oat(&["log", "show", "--run", "run-quiet"]).unwrap();
    assert_eq!(quiet["entries"], json!([]));
}

/// BVA on `--limit` against five entries: it keeps the newest, never more than there are.
#[test]
fn log_show_limit_keeps_the_newest_entries() {
    let world = World::new();
    five_entries(&world);
    for (limit, expected) in [("0", 0), ("1", 1), ("4", 4), ("5", 5), ("6", 5), ("200", 5)] {
        let shown = world.oat(&["log", "show", "--run", "run-1", "--limit", limit]).unwrap();
        let shown = events_of(&shown);
        assert_eq!(shown.len(), expected, "--limit {limit}");
        if expected > 0 {
            assert_eq!(shown.last().map(String::as_str), Some("agent_exit"), "the newest is kept");
        }
    }
    let one = world.oat(&["log", "show", "--run", "run-1", "--limit", "2"]).unwrap();
    assert_eq!(events_of(&one), ["agent_enter", "agent_exit"]);
}

#[test]
fn log_show_filters_by_agent_and_by_event_and_both_at_once() {
    let world = World::new();
    five_entries(&world);
    let by_agent = world.oat(&["log", "show", "--run", "run-1", "--agent", "worker"]).unwrap();
    assert_eq!(events_of(&by_agent), ["agent_enter", "agent_exit"]);
    let by_event = world.oat(&["log", "show", "--run", "run-1", "--event", "agent_enter"]).unwrap();
    assert_eq!(events_of(&by_event), ["agent_enter", "agent_enter"]);
    let both = world
        .oat(&["log", "show", "--run", "run-1", "--agent", "reviewer", "--event", "agent_enter"])
        .unwrap();
    assert_eq!(events_of(&both), ["agent_enter"]);
    let none = world.oat(&["log", "show", "--run", "run-1", "--agent", "nobody"]).unwrap();
    assert_eq!(events_of(&none), Vec::<String>::new());
    // The filter applies before the limit: the newest of the matching entries.
    let limited = world
        .oat(&["log", "show", "--run", "run-1", "--event", "agent_enter", "--limit", "1"])
        .unwrap();
    assert_eq!(limited["entries"][0]["agent"], "reviewer");
}

/// BVA on `--since` given in the log's own format: an entry at exactly that instant is
/// included, one a nanosecond before is not.
#[test]
fn log_show_since_includes_an_entry_at_exactly_that_instant() {
    let world = World::new();
    five_entries(&world);
    let since = |stamp: &str| {
        events_of(&world.oat(&["log", "show", "--run", "run-1", "--since", stamp]).unwrap())
    };
    assert_eq!(since("2026-09-26T01:03:00.000000000Z"), ["agent_enter", "agent_exit"]);
    assert_eq!(since("2026-09-26T01:02:59.999999999Z"), ["agent_enter", "agent_exit"]);
    assert_eq!(since("2026-09-26T01:03:00.000000001Z"), ["agent_exit"]);
    assert_eq!(since("2026-09-27"), Vec::<String>::new());
    assert_eq!(since("2026-09-26").len(), 5);
}

/// `--since 2026-09-26T01:03:00Z` is the same instant written without a fraction, the form
/// a person types and the form RFC 3339 allows. Compared as text, every entry inside that
/// second sorts before it (`.` < `Z`), so the entry at exactly 01:03:00 is dropped.
#[test]
#[ignore = "bug: log show --since compares timestamps as text and drops entries within the given second"]
fn log_show_since_without_a_fraction_includes_an_entry_at_that_second() {
    let world = World::new();
    five_entries(&world);
    let shown = world
        .oat(&["log", "show", "--run", "run-1", "--since", "2026-09-26T01:03:00Z"])
        .unwrap();
    assert_eq!(events_of(&shown), ["agent_enter", "agent_exit"]);
}

#[test]
fn log_show_as_text_is_one_line_per_entry_with_time_event_and_agent() {
    let world = World::new();
    five_entries(&world);
    let shown = world.oat(&["log", "show", "--run", "run-1", "--format", "text", "--limit", "2"]).unwrap();
    assert_eq!(
        shown["text"],
        "2026-09-26T01:03:00.000000000Z agent_enter reviewer\n2026-09-26T01:04:00.000000000Z agent_exit worker"
    );
    let empty = world.oat(&["log", "show", "--run", "run-1", "--format", "text", "--limit", "0"]).unwrap();
    assert_eq!(empty["text"], "");
}

// --- log agents and log runs -------------------------------------------------------------

#[test]
fn log_agents_names_each_agent_once_in_order_and_skips_entries_without_one() {
    let world = World::new();
    five_entries(&world);
    world.at("run-1", "01:05:00", events::NOTE, Some("worker"));
    let agents = world.oat(&["log", "agents", "--run", "run-1"]).unwrap();
    assert_eq!(agents, json!({"run_id": "run-1", "agents": ["oat-meta", "reviewer", "worker"]}));
}

#[test]
fn log_runs_lists_every_run_with_whether_it_is_open() {
    let world = World::new();
    assert_eq!(world.oat(&["log", "runs"]).unwrap(), json!({"runs": []}));
    world.run("run-b", "/repos/pottery", true);
    world.run("run-a", "/repos/pottery", false);
    assert_eq!(
        world.oat(&["log", "runs"]).unwrap(),
        json!({"runs": [{"run_id": "run-a", "open": true}, {"run_id": "run-b", "open": false}]})
    );
}

/// A console observes only its own repository's Runs (ADR-0005); `--repo` matches the path
/// however it is spelled.
#[test]
fn log_runs_for_a_repository_lists_only_that_repositorys_runs() {
    let world = World::new();
    let pottery = world.dir.path().join("pottery");
    let kiln = world.dir.path().join("kiln");
    std::fs::create_dir_all(&pottery).unwrap();
    std::fs::create_dir_all(&kiln).unwrap();
    world.run("run-p", &pottery.display().to_string(), false);
    world.run("run-k", &kiln.display().to_string(), false);

    let spelled = world.dir.path().join("kiln/../pottery");
    let listed = world.oat(&["log", "runs", "--repo", &spelled.display().to_string()]).unwrap();
    assert_eq!(listed, json!({"runs": [{"run_id": "run-p", "open": true}]}));
    let elsewhere = world.oat(&["log", "runs", "--repo", "/no/such/repository"]).unwrap();
    assert_eq!(elsewhere, json!({"runs": []}));
}

/// The live view's picker skips a Run whose record it cannot read and lists the rest
/// (`tui::model::run_summaries`). `log runs` fails outright instead — even with `--repo`
/// naming a repository the damaged Run does not belong to, so one bad Run anywhere on the
/// machine blinds every console.
#[test]
#[ignore = "bug: one unreadable Run record makes log runs fail for every repository"]
fn log_runs_for_a_repository_is_not_blinded_by_another_repositorys_damaged_run() {
    let world = World::new();
    let pottery = world.dir.path().join("pottery");
    std::fs::create_dir_all(&pottery).unwrap();
    world.run("run-p", &pottery.display().to_string(), false);
    world.run("run-elsewhere", "/repos/elsewhere", false);
    std::fs::write(world.state().join("runs/run-elsewhere/run.json"), "{ not json").unwrap();

    let listed = world.oat(&["log", "runs", "--repo", &pottery.display().to_string()]).unwrap();
    assert_eq!(listed, json!({"runs": [{"run_id": "run-p", "open": true}]}));
}

/// Reading a Run whose log has a damaged line is reported to the caller, not shown as an
/// empty or partial history.
#[test]
fn log_show_and_log_agents_report_a_damaged_log_rather_than_an_empty_one() {
    let world = World::new();
    five_entries(&world);
    use std::io::Write;
    std::fs::OpenOptions::new()
        .append(true)
        .open(world.state().join("log/run-1.jsonl"))
        .unwrap()
        .write_all(b"{\"timestamp\":")
        .unwrap();
    assert!(world.oat(&["log", "show", "--run", "run-1"]).is_err());
    assert!(world.oat(&["log", "agents", "--run", "run-1"]).is_err());
}
