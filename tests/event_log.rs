// SPDX-License-Identifier: MIT
// Copyright (c) 2026 oat-agents contributors

//! The workflow log as files on disk: where it is kept, what one entry looks like once
//! written, how a Run's entries are read back, and what happens when the directory or a
//! line is not what the writer left.

use oat_agents::environment::{log_dir, TestEnvironment};
use oat_agents::event_log::{events, now_iso, EventLog, LogEntry};
use oat_agents::store::{DispatchRecord, RunRecord, Store};
use oat_agents::tui::model::RunSnapshot;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

fn entry(run_id: &str, event: &str) -> LogEntry {
    LogEntry {
        timestamp: now_iso(),
        run_id: run_id.to_string(),
        dispatch_id: None,
        agent: None,
        event: event.to_string(),
        details: None,
    }
}

fn log_in(dir: &Path) -> EventLog {
    EventLog::for_dir(Some(dir.join("log")))
}

// --- Where the log is kept (equivalence partitioning on the environment) ----------------

#[test]
fn the_log_directory_is_resolved_override_then_xdg_then_home() {
    let home = PathBuf::from("/home/potter");
    let plain = TestEnvironment::new(home.clone());
    assert_eq!(log_dir(&plain), Some(home.join(".local/state/oat-agents/log")));

    let xdg = TestEnvironment::new(home.clone()).with_var("XDG_STATE_HOME", "/state");
    assert_eq!(log_dir(&xdg), Some(PathBuf::from("/state/oat-agents/log")));

    let both = TestEnvironment::new(home)
        .with_var("XDG_STATE_HOME", "/state")
        .with_var("OAT_AGENTS_LOG_DIR", "/override");
    assert_eq!(log_dir(&both), Some(PathBuf::from("/override")));
}

#[test]
fn an_event_log_opened_from_the_environment_writes_where_log_dir_says() {
    let dir = tempfile::tempdir().unwrap();
    let env = TestEnvironment::new(dir.path().join("home"))
        .with_var("OAT_AGENTS_LOG_DIR", dir.path().join("chosen").display().to_string());
    let log = EventLog::open(&env);
    assert_eq!(log.dir(), Some(dir.path().join("chosen").as_path()));
    log.record(&entry("run-1", events::NOTE)).unwrap();
    assert!(dir.path().join("chosen/run-1.jsonl").is_file());
}

/// `log_dir`'s contract: no directory disables logging, and never fails the caller.
#[test]
fn without_a_log_directory_recording_succeeds_and_nothing_is_read_back() {
    let log = EventLog::for_dir(None);
    assert_eq!(log.dir(), None);
    log.record(&entry("run-1", events::RUN_CREATED)).unwrap();
    assert!(log.read_run("run-1").unwrap().is_empty());
    assert!(log.known_runs().is_empty());
}

// --- What one entry looks like ------------------------------------------------------------

#[test]
fn the_log_directory_is_created_on_the_first_entry_one_file_per_run() {
    let dir = tempfile::tempdir().unwrap();
    let log = EventLog::for_dir(Some(dir.path().join("deep/nested/log")));
    log.record(&entry("run-a", events::RUN_CREATED)).unwrap();
    log.record(&entry("run-b", events::RUN_CREATED)).unwrap();
    log.record(&entry("run-a", events::RUN_CLOSED)).unwrap();

    let read = |run| fs::read_to_string(dir.path().join(format!("deep/nested/log/{run}.jsonl"))).unwrap();
    assert_eq!(read("run-a").lines().count(), 2);
    assert_eq!(read("run-b").lines().count(), 1);
}

/// Absent optional fields are left out of the line rather than written as `null`.
#[test]
fn one_entry_is_one_json_line_without_its_absent_fields() {
    let dir = tempfile::tempdir().unwrap();
    let log = log_in(dir.path());
    log.record(&entry("run-1", events::RUN_CLOSED)).unwrap();
    let text = fs::read_to_string(dir.path().join("log/run-1.jsonl")).unwrap();
    assert!(text.ends_with('\n'));
    assert_eq!(text.lines().count(), 1);
    let line: Value = serde_json::from_str(text.trim_end()).unwrap();
    let keys: Vec<&str> = line.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(keys.len(), 3, "{keys:?}");
    for key in ["timestamp", "run_id", "event"] {
        assert!(keys.contains(&key), "{key} missing from {keys:?}");
    }
}

/// Text with newlines, quotes and non-ASCII must stay inside its one line.
#[test]
fn every_field_survives_a_round_trip_even_text_that_would_break_a_line() {
    let dir = tempfile::tempdir().unwrap();
    let log = log_in(dir.path());
    let written = LogEntry {
        timestamp: "2026-09-26T01:00:00.000000000Z".to_string(),
        run_id: "run-1".to_string(),
        dispatch_id: Some("dispatch-1".to_string()),
        agent: Some("worker".to_string()),
        event: events::NEEDS_HUMAN.to_string(),
        details: Some(json!({"message": "which glaze?\n\"celadon\" or 天目", "seq": 3})),
    };
    log.record(&written).unwrap();
    let text = fs::read_to_string(dir.path().join("log/run-1.jsonl")).unwrap();
    assert_eq!(text.lines().count(), 1);

    let read = log.read_run("run-1").unwrap();
    assert_eq!(read.len(), 1);
    let read = &read[0];
    assert_eq!(read.timestamp, written.timestamp);
    assert_eq!(read.run_id, written.run_id);
    assert_eq!(read.dispatch_id, written.dispatch_id);
    assert_eq!(read.agent, written.agent);
    assert_eq!(read.event, written.event);
    assert_eq!(read.details, written.details);
}

#[test]
fn entries_read_back_in_the_order_they_were_appended() {
    let dir = tempfile::tempdir().unwrap();
    let log = log_in(dir.path());
    let order = [events::RUN_CREATED, events::AGENT_ENTER, events::NOTE, events::AGENT_EXIT, events::RUN_CLOSED];
    for event in order {
        log.record(&entry("run-1", event)).unwrap();
    }
    let read: Vec<String> = log.read_run("run-1").unwrap().into_iter().map(|e| e.event).collect();
    assert_eq!(read, order);
}

// --- Reading a Run back -------------------------------------------------------------------

#[test]
fn a_run_with_no_log_file_reads_as_empty_not_as_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let log = log_in(dir.path());
    assert!(log.read_run("never-recorded").unwrap().is_empty());
    log.record(&entry("other", events::NOTE)).unwrap();
    assert!(log.read_run("never-recorded").unwrap().is_empty());
}

#[test]
fn blank_and_whitespace_lines_are_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let log = log_in(dir.path());
    log.record(&entry("run-1", events::RUN_CREATED)).unwrap();
    fs::OpenOptions::new()
        .append(true)
        .open(dir.path().join("log/run-1.jsonl"))
        .unwrap()
        .write_all(b"\n   \n\t\n")
        .unwrap();
    log.record(&entry("run-1", events::RUN_CLOSED)).unwrap();
    assert_eq!(log.read_run("run-1").unwrap().len(), 2);
}

#[test]
fn known_runs_lists_only_jsonl_files_sorted_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let log = log_in(dir.path());
    assert!(log.known_runs().is_empty(), "a log directory not yet created has no runs");
    for run in ["run-c", "run-a", "run-b"] {
        log.record(&entry(run, events::RUN_CREATED)).unwrap();
    }
    fs::write(dir.path().join("log/notes.txt"), "not a run").unwrap();
    fs::write(dir.path().join("log/run-d.jsonl.bak"), "not a run").unwrap();
    assert_eq!(log.known_runs(), ["run-a", "run-b", "run-c"]);
}

// --- Failures -----------------------------------------------------------------------------

/// The caller learns the entry was not written; `record` does not pretend.
#[test]
fn recording_where_the_log_directory_is_a_file_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("log"), "a file, not a directory").unwrap();
    let log = log_in(dir.path());
    assert!(log.record(&entry("run-1", events::NOTE)).is_err());
}

/// A line that is not JSON at all is reported, not silently dropped, by `read_run`.
#[test]
fn reading_a_run_with_a_corrupt_line_reports_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let log = log_in(dir.path());
    log.record(&entry("run-1", events::RUN_CREATED)).unwrap();
    fs::OpenOptions::new()
        .append(true)
        .open(dir.path().join("log/run-1.jsonl"))
        .unwrap()
        .write_all(b"{\"timestamp\":\"2026-09-26T01:00:00Z\",\"run_id\":\"run-1\",\"ev")
        .unwrap();
    assert!(log.read_run("run-1").is_err());
}

fn run_record(run_id: &str) -> RunRecord {
    RunRecord {
        id: run_id.to_string(),
        name: "glaze".to_string(),
        repo: "/repos/pottery".to_string(),
        base_branch: "main".to_string(),
        backend: "claude".to_string(),
        created_at: "2026-09-26T01:00:00.000000000Z".to_string(),
        closed_at: None,
        plugins: Vec::new(),
        meta_worktree: None,
        meta_dispatch_id: None,
        goal: Some("Glaze every pot".to_string()),
        role_limits: Default::default(),
        role_settings: Default::default(),
    }
}

/// A process killed mid-append leaves a torn last line. The workflow log is "the only place
/// an observer reads a Run from" (`.dev_docs/CONTEXT.md`), so every entry before the tear
/// must still reach the live view. Today the whole Run's timeline comes back empty, and
/// nothing says why.
#[test]
#[ignore = "bug: one torn line in the workflow log empties the live view's whole timeline"]
fn a_torn_last_line_does_not_hide_the_entries_before_it_from_the_live_view() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::for_root(dir.path().join("runs"));
    let log = log_in(dir.path());
    store.create_run(&run_record("run-1")).unwrap();
    for event in [events::RUN_CREATED, events::NOTE, events::NEEDS_HUMAN] {
        log.record(&entry("run-1", event)).unwrap();
    }
    fs::OpenOptions::new()
        .append(true)
        .open(dir.path().join("log/run-1.jsonl"))
        .unwrap()
        .write_all(b"{\"timestamp\":\"2026-09-26T01:00:00Z\",\"run_id\":\"ru")
        .unwrap();

    let snapshot = RunSnapshot::read(&store, &log, "run-1").unwrap();
    assert_eq!(snapshot.events.len(), 3);
}

/// Every agent of a Run appends to the same file from its own process. With `O_APPEND`, one
/// `write` is placed whole, but `record` hands the line and its newline to the kernel as
/// separate writes, so two writers can interleave into one line that is not JSON.
#[test]
#[ignore = "bug: concurrent appends to one Run's workflow log can interleave into corrupt lines"]
fn entries_appended_concurrently_are_all_read_back_intact() {
    const WRITERS: usize = 8;
    const EACH: usize = 400;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("log");
    let handles: Vec<_> = (0..WRITERS)
        .map(|writer| {
            let path = path.clone();
            std::thread::spawn(move || {
                // Each writer opens its own log, as each agent process does.
                let log = EventLog::for_dir(Some(path));
                for seq in 0..EACH {
                    let mut entry = entry("run-1", events::NOTE);
                    entry.agent = Some(format!("writer-{writer}"));
                    entry.details = Some(json!({"seq": seq, "message": "x".repeat(200)}));
                    log.record(&entry).unwrap();
                }
            })
        })
        .collect();
    for handle in handles {
        handle.join().unwrap();
    }

    let text = fs::read_to_string(path.join("run-1.jsonl")).unwrap();
    let torn = text
        .lines()
        .filter(|line| serde_json::from_str::<Value>(line).is_err())
        .count();
    assert_eq!(torn, 0, "{torn} of {} lines are not JSON", text.lines().count());
    assert_eq!(EventLog::for_dir(Some(path)).read_run("run-1").unwrap().len(), WRITERS * EACH);
}

/// The picker lists every Run it can read; a Run whose record is missing is left out rather
/// than failing the whole list.
#[test]
fn the_picker_skips_a_run_it_cannot_read_and_lists_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::for_root(dir.path().join("runs"));
    let log = log_in(dir.path());
    store.create_run(&run_record("run-good")).unwrap();
    store.create_run(&run_record("run-bad")).unwrap();
    // Damage the second Run's record in place.
    fs::write(dir.path().join("runs/run-bad/run.json"), "{ not json").unwrap();

    let ids: Vec<String> = oat_agents::tui::model::run_summaries(&store, &log)
        .into_iter()
        .map(|summary| summary.run_id)
        .collect();
    assert_eq!(ids, ["run-good"]);
}

/// The roster's hash_id comes from the Dispatch's record, the same derivation the launch
/// used (`.dev_docs/CONTEXT.md`, *hash_id*), and the timeline rows carry it.
#[test]
fn timeline_rows_carry_the_hash_id_of_the_dispatch_they_are_about() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::for_root(dir.path().join("runs"));
    let log = log_in(dir.path());
    let run = run_record("run-1");
    store.create_run(&run).unwrap();
    let dispatch = DispatchRecord {
        id: "dispatch-1".to_string(),
        run_id: "run-1".to_string(),
        role: "worker".to_string(),
        backend: "claude".to_string(),
        worktree: "/repos/pottery.oat-glaze-worker".to_string(),
        branch: "oat/glaze/worker".to_string(),
        created_at: "2026-09-26T01:01:00.000000000Z".to_string(),
        env_id: None,
        image_id: None,
        env_skipped: None,
        settled: None,
        report: None,
        released_at: None,
        name: Some("kiln".to_string()),
        model: None,
        effort: None,
    };
    store.create_dispatch(&dispatch).unwrap();
    let mut enter = entry("run-1", events::AGENT_ENTER);
    enter.dispatch_id = Some("dispatch-1".to_string());
    enter.agent = Some("worker".to_string());
    log.record(&enter).unwrap();
    let mut stray = entry("run-1", events::NOTE);
    stray.dispatch_id = Some("dispatch-unknown".to_string());
    log.record(&stray).unwrap();

    let snapshot = RunSnapshot::read(&store, &log, "run-1").unwrap();
    let expected = dispatch.hash_id(&run);
    assert!(expected.starts_with("worker-") && expected.ends_with("-kiln"), "{expected}");
    assert_eq!(snapshot.events[0]["hash_id"], json!(expected));
    assert_eq!(snapshot.events[0]["role"], json!("worker"));
    // An entry about a Dispatch the Store does not know keeps its id but gets no hash_id.
    assert_eq!(snapshot.events[1]["dispatch_id"], json!("dispatch-unknown"));
    assert!(snapshot.events[1].get("hash_id").is_none());
}
