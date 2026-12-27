// SPDX-License-Identifier: MIT
// Copyright (c) 2026 oat-agents contributors

//! A Dispatch's Claude Code transcript as the live view reads it: finding the file, laying
//! out its turns, the pulse that says whether the agent is working, and the session summary
//! (model, effort, context) the roster shows.

use oat_agents::transcript::{
    find_transcript, pulse_from, render, session, Doing, Liveness, Pulse, RowKind, OVERRUN_AFTER_MS,
    QUIET_AFTER_MS,
};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

fn lines(entries: &[Value]) -> String {
    entries.iter().map(Value::to_string).collect::<Vec<_>>().join("\n")
}

fn write(dir: &Path, name: &str, entries: &[Value]) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    fs::write(&path, lines(entries)).unwrap();
    path
}

fn user(text: &str) -> Value {
    json!({"type": "user", "timestamp": "2026-09-22T01:00:00.000Z", "message": {"role": "user", "content": text}})
}

fn assistant(blocks: Value) -> Value {
    json!({"type": "assistant", "timestamp": "2026-09-22T01:00:01.000Z", "message": {"role": "assistant", "content": blocks}})
}

fn at(stamp: &str, blocks: Value) -> Value {
    json!({"type": "assistant", "timestamp": stamp, "message": {"role": "assistant", "content": blocks}})
}

// --- Finding the transcript --------------------------------------------------------------

/// The project directory Claude Code keeps for `/work/pottery.oat-glaze-worker`.
const WORKTREE: &str = "/work/pottery.oat-glaze-worker";
const PROJECT: &str = "-work-pottery-oat-glaze-worker";

#[test]
fn the_newest_jsonl_file_in_the_worktrees_project_directory_is_the_transcript() {
    let root = tempfile::tempdir().unwrap();
    let project = root.path().join(PROJECT);
    let old = write(&project, "old.jsonl", &[user("first")]);
    let new = write(&project, "new.jsonl", &[user("second")]);
    fs::write(project.join("notes.txt"), "not a transcript").unwrap();
    let earlier = SystemTime::now() - Duration::from_secs(3600);
    fs::File::options().write(true).open(&old).unwrap().set_modified(earlier).unwrap();

    assert_eq!(find_transcript(root.path(), "claude", WORKTREE), Some(new));
}

/// EP: no project directory, an empty one, a backend other than Claude, an unknown backend.
#[test]
fn there_is_no_transcript_without_a_claude_session_file_for_that_worktree() {
    let root = tempfile::tempdir().unwrap();
    assert_eq!(find_transcript(root.path(), "claude", WORKTREE), None, "no project directory");
    fs::create_dir_all(root.path().join(PROJECT)).unwrap();
    assert_eq!(find_transcript(root.path(), "claude", WORKTREE), None, "no .jsonl in it");
    write(&root.path().join(PROJECT), "s.jsonl", &[user("hi")]);
    assert!(find_transcript(root.path(), "claude", WORKTREE).is_some());
    assert_eq!(find_transcript(root.path(), "codex", WORKTREE), None);
    assert_eq!(find_transcript(root.path(), "a-backend-from-the-future", WORKTREE), None);
    assert_eq!(find_transcript(root.path(), "claude", "/work/elsewhere"), None);
}

/// Claude Code names a project directory after the worktree's path with every character
/// that is not a letter or digit turned into `-` — an `_` included (`/work/my_pots` is kept
/// under `-work-my-pots`). The lookup only turns `/` and `.` into `-`, so a worktree whose
/// path holds an `_` never finds its transcript: the roster shows no spend, model or pulse
/// for it.
#[test]
#[ignore = "bug: a worktree path with an underscore never finds its Claude Code transcript"]
fn a_worktree_path_with_an_underscore_finds_its_transcript() {
    let root = tempfile::tempdir().unwrap();
    let path = write(&root.path().join("-work-my-pots-oat-glaze-worker"), "s.jsonl", &[user("hi")]);
    assert_eq!(find_transcript(root.path(), "claude", "/work/my_pots.oat-glaze-worker"), Some(path));
}

// --- Laying out the turns ----------------------------------------------------------------

#[test]
fn the_first_thing_typed_is_the_prompt_and_anything_typed_later_is_the_operator() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "s.jsonl", &[
        user("Glaze every pot"),
        assistant(json!([{"type": "text", "text": "On it."}])),
        user("Use the celadon"),
        user("And fire the kiln"),
    ]);
    let kinds: Vec<RowKind> = render(&path, 100).iter().map(|row| row.kind).collect();
    assert_eq!(kinds, [RowKind::Prompt, RowKind::Text, RowKind::You, RowKind::You]);
}

/// EP over the block types an assistant turn carries, and what is left out.
#[test]
fn each_block_type_becomes_its_own_row_and_notes_nobody_said_are_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "s.jsonl", &[
        user("Glaze every pot"),
        json!({"type": "user", "isMeta": true, "timestamp": "2026-09-22T01:00:00.500Z",
               "message": {"role": "user", "content": "Caveat: injected by the client"}}),
        assistant(json!([
            {"type": "thinking", "thinking": "Which glaze first?"},
            {"type": "text", "text": "Starting with the bowls."},
            {"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "ls kiln/"}},
            {"type": "image", "source": "ignored"},
        ])),
        json!({"type": "user", "timestamp": "2026-09-22T01:00:02.000Z", "message": {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "t1", "content": "bowl.stl\nvase.stl"}]}}),
        json!("not an object"),
    ]);
    fs::write(&path, format!("{}\nnot json at all\n", fs::read_to_string(&path).unwrap())).unwrap();
    let rows = render(&path, 100);
    let shown: Vec<(RowKind, &str)> = rows.iter().map(|row| (row.kind, row.text.as_str())).collect();
    assert_eq!(
        shown,
        [
            (RowKind::Prompt, "Glaze every pot"),
            (RowKind::Thinking, "Which glaze first?"),
            (RowKind::Text, "Starting with the bowls."),
            (RowKind::Tool, "Bash {\"command\":\"ls kiln/\"}"),
            (RowKind::Result, "bowl.stl vase.stl"),
        ]
    );
    assert_eq!(rows[1].time, "2026-09-22T01:00:01.000Z");
}

/// BVA on the condensing limits: a tool's input is cut at 160 characters and its output at
/// 240, each with `...` taking the last three; at the limit nothing is cut.
#[test]
fn tool_input_and_output_are_cut_to_their_limits_on_one_line() {
    let dir = tempfile::tempdir().unwrap();
    // `{"k":"…"}` is 8 characters around the value.
    let input = |len: usize| json!({"k": "x".repeat(len - 8)});
    let path = write(dir.path(), "s.jsonl", &[
        assistant(json!([
            {"type": "tool_use", "id": "a", "name": "T", "input": input(160)},
            {"type": "tool_use", "id": "b", "name": "T", "input": input(161)},
            {"type": "tool_result", "tool_use_id": "a", "content": "y".repeat(240)},
            {"type": "tool_result", "tool_use_id": "b", "content": "y".repeat(241)},
            {"type": "tool_result", "tool_use_id": "c", "content": [{"type": "text", "text": "z"}]},
        ])),
    ]);
    let rows = render(&path, 100);
    let input_of = |row: usize| rows[row].text.strip_prefix("T ").unwrap().to_string();
    assert_eq!(input_of(0).chars().count(), 160);
    assert!(!input_of(0).ends_with("..."));
    assert_eq!(input_of(1).chars().count(), 160);
    assert!(input_of(1).ends_with("..."));
    assert_eq!(rows[2].text.chars().count(), 240);
    assert!(!rows[2].text.ends_with("..."));
    assert_eq!(rows[3].text.chars().count(), 240);
    assert!(rows[3].text.ends_with("..."));
    assert_eq!(rows[4].text, r#"[{"text":"z","type":"text"}]"#, "structured output is shown as JSON");
}

#[test]
fn condensing_counts_characters_so_non_ascii_output_is_never_cut_inside_a_character() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "s.jsonl", &[
        assistant(json!([{"type": "tool_result", "tool_use_id": "a", "content": "釉".repeat(300)}])),
    ]);
    let rows = render(&path, 100);
    assert_eq!(rows[0].text.chars().count(), 240);
    assert!(rows[0].text.starts_with("釉釉") && rows[0].text.ends_with("..."));
}

/// BVA on `limit`: it keeps the newest rows.
#[test]
fn render_keeps_the_newest_rows_up_to_its_limit_and_blank_turns_are_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "s.jsonl", &[
        user("one"),
        assistant(json!([{"type": "text", "text": "   "}, {"type": "text", "text": "two"}])),
        assistant(json!([{"type": "text", "text": "three"}])),
    ]);
    let texts = |limit| render(&path, limit).into_iter().map(|row| row.text).collect::<Vec<_>>();
    assert_eq!(texts(0), Vec::<String>::new());
    assert_eq!(texts(1), ["three"]);
    assert_eq!(texts(3), ["one", "two", "three"]);
    assert_eq!(texts(4), ["one", "two", "three"]);
    assert!(render(&dir.path().join("missing.jsonl"), 10).is_empty());
}

// --- The pulse ---------------------------------------------------------------------------

#[test]
fn a_transcript_without_a_readable_timestamp_has_no_pulse() {
    assert_eq!(pulse_from(""), None);
    assert_eq!(pulse_from(&lines(&[json!({"message": {"content": []}})])), None);
    assert_eq!(pulse_from(&lines(&[at("yesterday", json!([]))])), None);
    assert_eq!(pulse_from("not json"), None);
}

/// The pulse is the newest instant in the file, wherever its line falls.
#[test]
fn the_pulse_is_the_newest_timestamp_even_when_lines_are_out_of_order() {
    let pulse = pulse_from(&lines(&[
        at("2026-09-22T01:00:05.000Z", json!([])),
        at("2026-09-22T01:00:09.000Z", json!([])),
        at("2026-09-22T01:00:07.000Z", json!([])),
    ]))
    .unwrap();
    let expected = chrono::DateTime::parse_from_rfc3339("2026-09-22T01:00:09.000Z").unwrap().timestamp_millis();
    assert_eq!(pulse.at, expected);
    assert_eq!(pulse.doing, Doing::Turn);
}

/// EP over tool calls: none, one answered, one outstanding, two outstanding (the older is
/// named), one answered out of two.
#[test]
fn the_pulse_names_the_oldest_tool_call_still_waiting_for_its_result() {
    let use_ = |id: &str, name: &str| json!({"type": "tool_use", "id": id, "name": name, "input": {}});
    let result = |id: &str| json!({"type": "tool_result", "tool_use_id": id, "content": "ok"});
    let doing = |blocks: Vec<Value>| {
        pulse_from(&lines(&blocks.into_iter().map(|b| at("2026-09-22T01:00:00Z", json!([b]))).collect::<Vec<_>>()))
            .unwrap()
            .doing
    };
    assert_eq!(doing(vec![use_("a", "Bash"), result("a")]), Doing::Turn);
    assert_eq!(doing(vec![use_("a", "Bash")]), Doing::Tool("Bash".into()));
    assert_eq!(doing(vec![use_("a", "Bash"), use_("b", "Read")]), Doing::Tool("Bash".into()));
    assert_eq!(doing(vec![use_("a", "Bash"), use_("b", "Read"), result("a")]), Doing::Tool("Read".into()));
    assert_eq!(doing(vec![json!({"type": "tool_use", "id": "a"})]), Doing::Tool("tool".into()), "an unnamed tool");
}

fn pulse(doing: Doing) -> Pulse {
    Pulse { at: 1_000_000, doing }
}

/// BVA on the quiet window: silent for exactly `QUIET_AFTER_MS` is still working, one
/// millisecond more is stalled. A turn the clock has not reached yet is silent for 0.
#[test]
fn a_turn_stalls_one_millisecond_after_the_quiet_window() {
    let turn = pulse(Doing::Turn);
    assert_eq!(turn.silent_ms(turn.at - 5_000), 0);
    assert_eq!(turn.liveness(turn.at, QUIET_AFTER_MS), Liveness::Working);
    assert_eq!(turn.liveness(turn.at + QUIET_AFTER_MS, QUIET_AFTER_MS), Liveness::Working);
    assert_eq!(turn.liveness(turn.at + QUIET_AFTER_MS + 1, QUIET_AFTER_MS), Liveness::Stalled);
    assert_eq!(turn.outstanding(), None);
    assert_eq!(Liveness::Stalled.as_str(), "stalled");
    assert_eq!(Liveness::Working.as_str(), "working");
    assert_eq!(Liveness::Waiting.as_str(), "waiting");
}

/// BVA on the overrun limit: a tool call silent for exactly `OVERRUN_AFTER_MS` is not yet
/// overrunning, one millisecond more is; a turn never overruns.
#[test]
fn a_tool_call_overruns_one_millisecond_after_the_overrun_limit() {
    let tool = pulse(Doing::Tool("Bash".into()));
    let overrun = |silent| tool.overrunning(tool.at + silent, QUIET_AFTER_MS, OVERRUN_AFTER_MS);
    assert!(!overrun(OVERRUN_AFTER_MS));
    assert!(overrun(OVERRUN_AFTER_MS + 1));
    assert_eq!(tool.liveness(tool.at + OVERRUN_AFTER_MS * 10, QUIET_AFTER_MS), Liveness::Working);
    assert_eq!(tool.outstanding().as_deref(), Some("Bash"));
    let turn = pulse(Doing::Turn);
    assert!(!turn.overrunning(turn.at + OVERRUN_AFTER_MS * 10, QUIET_AFTER_MS, OVERRUN_AFTER_MS));
}

/// The pulse reads a transcript this crate did not write. Its timestamps go through
/// `epoch_millis`, so a malformed one panics the live view's poll (killelder/oat-agents#12)
/// instead of being skipped like any other line that does not parse.
#[test]
#[ignore = "bug: a non-ASCII fractional second in a transcript panics the pulse (#12)"]
fn a_malformed_timestamp_in_a_transcript_is_skipped_by_the_pulse() {
    let contents = lines(&[
        at("2026-09-22T01:00:00.000Z", json!([])),
        at("2026-09-22T01:00:09.ééZ", json!([])),
    ]);
    let outcome = std::panic::catch_unwind(|| pulse_from(&contents));
    let pulse = outcome.expect("pulse_from must not panic").unwrap();
    let expected = chrono::DateTime::parse_from_rfc3339("2026-09-22T01:00:00.000Z").unwrap().timestamp_millis();
    assert_eq!(pulse.at, expected);
}

// --- The session summary -----------------------------------------------------------------

/// The newest assistant turn says what the session runs on now and how full its context is.
#[test]
fn the_session_reports_the_newest_turns_model_effort_and_context() {
    let dir = tempfile::tempdir().unwrap();
    let turn = |model: &str, effort: Value, per_turn: Value, input: u64| {
        json!({"type": "assistant", "timestamp": "2026-09-22T01:00:00Z", "effort": effort, "perTurnEffort": per_turn,
               "message": {"role": "assistant", "model": model, "content": [],
                           "usage": {"input_tokens": input, "cache_read_input_tokens": 1000,
                                     "cache_creation_input_tokens": 500, "output_tokens": 7}}})
    };
    let path = write(dir.path(), "s.jsonl", &[
        turn("claude-sonnet-4-5", json!("low"), Value::Null, 10),
        user("next"),
        turn("claude-opus-5-5", json!("medium"), json!("high"), 98_500),
    ]);
    let summary = session(&path);
    assert_eq!(summary.model.as_deref(), Some("claude-opus-5-5"));
    assert_eq!(summary.effort.as_deref(), Some("high"), "the per-turn effort wins over the session's");
    assert_eq!(summary.context, Some(100_000), "input + cache read + cache creation, not output");
    assert_eq!(summary.context_share(), Some(10.0), "of a one-million-token window");
    assert!(summary.pulse.is_some());

    let fallback = write(dir.path(), "f.jsonl", &[turn("a-model-nobody-priced", json!("low"), Value::Null, 0)]);
    let summary = session(&fallback);
    assert_eq!(summary.effort.as_deref(), Some("low"), "a null per-turn effort falls back to the session's");
    assert_eq!(summary.context_share(), None, "a share of a guessed window would mislead");

    let missing = session(&dir.path().join("missing.jsonl"));
    assert!(missing.model.is_none() && missing.pulse.is_none() && missing.context.is_none());
}
