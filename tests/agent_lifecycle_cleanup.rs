// SPDX-License-Identifier: MIT
// Copyright (c) 2026 oat-agents contributors

#![cfg(unix)]

mod common;

use clap::Parser;
use common::{PluginBuilder, TempRepo, TestWorld};
use oat_agents::environment::TestEnvironment;
use oat_agents::error::{codes, to_failure};
use oat_agents::event_log::{EventLog, events};
use oat_agents::role::memory::InMemoryCatalogBuilder;
use oat_agents::store::{Settlement, Store};
use oat_agents::{Cli, execute};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn command(env: &TestEnvironment, args: &[&str]) -> anyhow::Result<Value> {
    let mut argv = vec!["oat-agents"];
    argv.extend_from_slice(args);
    execute(
        Cli::try_parse_from(argv)?,
        env,
        &InMemoryCatalogBuilder::new().build(),
    )
}

fn git(repo: &Path, args: &[&str]) -> Vec<u8> {
    let output = Command::new("git")
        .current_dir(repo)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

// Capture user-visible work, including the index: merely keeping a directory is insufficient.
#[derive(Debug, PartialEq, Eq)]
struct SavedWork {
    readme: Vec<u8>,
    draft: Option<Vec<u8>>,
    index_readme: Vec<u8>,
    status: Vec<u8>,
    staged_diff: Vec<u8>,
    unstaged_diff: Vec<u8>,
    head: Vec<u8>,
}

impl SavedWork {
    fn capture(path: &Path) -> Self {
        Self {
            readme: fs::read(path.join("README.md")).unwrap(),
            draft: path
                .join("draft.txt")
                .exists()
                .then(|| fs::read(path.join("draft.txt")).unwrap()),
            index_readme: git(path, &["show", ":README.md"]),
            status: git(path, &["status", "--porcelain"]),
            staged_diff: git(path, &["diff", "--cached", "--binary"]),
            unstaged_diff: git(path, &["diff", "--binary"]),
            head: git(path, &["rev-parse", "HEAD"]),
        }
    }
}

struct Scenario {
    repo: TempRepo,
    world: TestWorld,
    env: TestEnvironment,
    store: Store,
    member_id: String,
    member_path: PathBuf,
    branch: String,
    base_head: Vec<u8>,
}

impl Scenario {
    fn new() -> Self {
        let repo = TempRepo::new();
        let world = TestWorld::new();
        PluginBuilder::new(&repo.path(), "fixture-plugin", "fixture-plugin")
            .role("fresh", "fresh", "Produce work that cleanup must preserve.")
            .with_default_core()
            .finish(&world, &repo.path(), "fixture-plugin", "fixture-plugin");
        let env = world.env().with_var("OAT_RUN_ID", "cleanup").with_var(
            "OAT_AGENTS_LOG_DIR",
            world.scratch.path().join("log").to_string_lossy(),
        );
        command(
            &env,
            &[
                "meta",
                "fire",
                "--repo",
                &repo.path().to_string_lossy(),
                "--name",
                "cleanup",
                "--prompt",
                "verify lifecycle cleanup",
                "--agent",
                "claude",
            ],
        )
        .unwrap();
        let member = command(
            &env,
            &[
                "role",
                "fire",
                "fresh",
                "--name",
                "author",
                "--prompt",
                "produce work",
            ],
        )
        .unwrap();
        let base_head = git(&repo.path(), &["rev-parse", "main"]);
        let store = Store::open(&env).unwrap();
        Self {
            repo,
            world,
            env,
            store,
            member_id: member["dispatch_id"].as_str().unwrap().to_owned(),
            member_path: PathBuf::from(member["worktree"].as_str().unwrap()),
            branch: member["branch"].as_str().unwrap().to_owned(),
            base_head,
        }
    }

    fn settle(&self) {
        command(
            &self.env,
            &[
                "dispatch",
                "done",
                "--dispatch",
                &self.member_id,
                "--outcome",
                "succeeded",
                "--report",
                "Work is available for review.",
            ],
        )
        .unwrap();
    }

    fn release(&self, remove_worktree: bool) -> Value {
        let mut args = vec!["dispatch", "release", "--dispatch", &self.member_id];
        if remove_worktree {
            args.push("--remove-worktree");
        }
        command(&self.env, &args).unwrap()
    }

    fn finish(&self) -> Value {
        self.settle();
        self.release(false);
        command(&self.env, &["meta", "finish"]).unwrap()
    }

    fn assert_preserved(&self, before: &SavedWork) {
        assert_eq!(&SavedWork::capture(&self.member_path), before);
        assert!(
            oat_agents::worktree::is_worktree_of(&self.repo.path(), &self.member_path).unwrap()
        );
        assert_eq!(
            git(&self.repo.path(), &["rev-parse", &self.branch]),
            before.head
        );
        assert_eq!(
            git(&self.repo.path(), &["rev-parse", "main"]),
            self.base_head
        );
        let entries = EventLog::open(&self.env).read_run("cleanup").unwrap();
        assert!(
            !entries.iter().any(|entry| {
                entry.dispatch_id.as_deref() == Some(&self.member_id)
                    && entry.event == events::WORKTREE_REMOVED
            }),
            "a kept worktree must not be logged as removed"
        );
    }

    fn assert_released_result_preserved(&self) {
        let saved = self
            .store
            .load_dispatch("cleanup", &self.member_id)
            .unwrap();
        assert!(saved.released_at.is_some());
        assert_eq!(saved.settled, Some(Settlement::Succeeded));
        assert_eq!(
            saved.report.as_deref(),
            Some("Work is available for review.")
        );
    }
}

fn member_cleanup<'a>(receipt: &'a Value, member_id: &str) -> &'a Value {
    receipt["dispatches"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["dispatch_id"] == member_id)
        .unwrap()
}

fn assert_kept(removal: &Value) {
    assert_eq!(removal["removed"], false, "{removal}");
    assert!(
        !removal["kept_reason"].as_str().unwrap().is_empty(),
        "{removal}"
    );
}

// TC-S3-01: release stops a session while retaining unstaged work and its settlement.
#[test]
fn release_preserves_unstaged_changes_without_force() {
    let scenario = Scenario::new();
    fs::write(
        scenario.member_path.join("README.md"),
        "Unstaged user work.\n",
    )
    .unwrap();
    let before = SavedWork::capture(&scenario.member_path);
    assert!(before.status.starts_with(b" M README.md"));
    scenario.settle();
    let released = scenario.release(true);
    assert_eq!(released["released"], true);
    assert_kept(&released["worktree"]);
    scenario.assert_preserved(&before);
    scenario.assert_released_result_preserved();
    let session = scenario
        .store
        .load_dispatch("cleanup", &scenario.member_id)
        .unwrap()
        .hash_id(&scenario.store.load_run("cleanup").unwrap());
    assert!(
        scenario.world.tmux_calls().iter().any(|call| {
            call.contains("kill-session") && call.contains(&format!("oat_{session}"))
        }),
        "release must request session shutdown even when the worktree is kept"
    );
}

// TC-S3-02: preserving the working file must also preserve the separately staged version.
#[test]
fn release_preserves_staged_changes_and_the_index_without_force() {
    let scenario = Scenario::new();
    fs::write(
        scenario.member_path.join("README.md"),
        "Staged user work.\n",
    )
    .unwrap();
    git(&scenario.member_path, &["add", "README.md"]);
    let before = SavedWork::capture(&scenario.member_path);
    assert!(before.status.starts_with(b"M  README.md"));
    assert!(!before.staged_diff.is_empty());
    scenario.settle();
    let released = scenario.release(true);
    assert_kept(&released["worktree"]);
    scenario.assert_preserved(&before);
    scenario.assert_released_result_preserved();
}

// TC-S3-03: a single untracked file is enough to prevent ordinary worktree removal.
#[test]
fn release_preserves_an_untracked_file_without_force() {
    let scenario = Scenario::new();
    fs::write(
        scenario.member_path.join("draft.txt"),
        b"User draft\n\0binary byte\n",
    )
    .unwrap();
    let before = SavedWork::capture(&scenario.member_path);
    assert_eq!(before.status, b"?? draft.txt\n");
    scenario.settle();
    let released = scenario.release(true);
    assert_kept(&released["worktree"]);
    scenario.assert_preserved(&before);
    scenario.assert_released_result_preserved();
}

// TC-S3-04: finish and a later explicit clean must retain mixed unfinished work.
#[test]
fn finish_and_clean_preserve_staged_unstaged_and_untracked_work() {
    let scenario = Scenario::new();
    fs::write(scenario.member_path.join("README.md"), "Staged version.\n").unwrap();
    git(&scenario.member_path, &["add", "README.md"]);
    fs::write(
        scenario.member_path.join("README.md"),
        "Later unstaged version.\n",
    )
    .unwrap();
    fs::write(scenario.member_path.join("draft.txt"), "Untracked draft.\n").unwrap();
    let before = SavedWork::capture(&scenario.member_path);
    assert!(before.status.starts_with(b"MM README.md"));
    let finished = scenario.finish();
    assert!(finished["closed_at"].is_string());
    assert!(!scenario.store.load_run("cleanup").unwrap().is_open());
    assert_kept(member_cleanup(&finished["cleanup"], &scenario.member_id));
    scenario.assert_preserved(&before);
    let cleaned = command(&scenario.env, &["run", "clean"]).unwrap();
    assert_kept(member_cleanup(&cleaned["runs"][0], &scenario.member_id));
    scenario.assert_preserved(&before);
    scenario.assert_released_result_preserved();
}

// TC-S3-05: at the zero/one changed-file boundary, cleanup resumes once work is saved/restored.
#[test]
fn clean_removes_a_clean_worktree_and_merged_branch_after_an_earlier_keep() {
    let scenario = Scenario::new();
    let original = fs::read(scenario.member_path.join("README.md")).unwrap();
    fs::write(
        scenario.member_path.join("README.md"),
        "One unfinished change.\n",
    )
    .unwrap();
    let finished = scenario.finish();
    assert_kept(member_cleanup(&finished["cleanup"], &scenario.member_id));
    fs::write(scenario.member_path.join("README.md"), &original).unwrap();
    assert!(git(&scenario.member_path, &["status", "--porcelain"]).is_empty());
    let cleaned = command(&scenario.env, &["run", "clean"]).unwrap();
    assert_eq!(
        member_cleanup(&cleaned["runs"][0], &scenario.member_id)["removed"],
        true
    );
    assert!(!scenario.member_path.exists());
    assert!(
        !oat_agents::worktree::is_worktree_of(&scenario.repo.path(), &scenario.member_path)
            .unwrap()
    );
    let branch_lookup = Command::new("git")
        .current_dir(scenario.repo.path())
        .args([
            "show-ref",
            "--verify",
            "--quiet",
            &format!("refs/heads/{}", scenario.branch),
        ])
        .status()
        .unwrap();
    assert_eq!(
        branch_lookup.code(),
        Some(1),
        "the already-merged branch should be absent"
    );
    assert_eq!(
        git(&scenario.repo.path(), &["rev-parse", "main"]),
        scenario.base_head
    );
    assert_eq!(
        fs::read(scenario.repo.path().join("README.md")).unwrap(),
        original
    );
    scenario.assert_released_result_preserved();
    let entries = EventLog::open(&scenario.env).read_run("cleanup").unwrap();
    assert!(entries.iter().any(
        |entry| entry.dispatch_id.as_deref() == Some(&scenario.member_id)
            && entry.event == events::WORKTREE_REMOVED
    ));
}

// TC-S3-06: clean directories may be removed, but unmerged commits must remain reachable.
#[test]
fn clean_keeps_unmerged_commits_reachable_after_worktree_removal_and_retry() {
    let scenario = Scenario::new();
    fs::write(
        scenario.member_path.join("README.md"),
        "Committed member result.\n",
    )
    .unwrap();
    let finished = scenario.finish();
    assert_kept(member_cleanup(&finished["cleanup"], &scenario.member_id));
    git(&scenario.member_path, &["add", "README.md"]);
    git(
        &scenario.member_path,
        &["commit", "-q", "-m", "save member result"],
    );
    let saved_commit = git(&scenario.member_path, &["rev-parse", "HEAD"]);
    assert_ne!(saved_commit, scenario.base_head);
    assert_eq!(
        git(
            &scenario.member_path,
            &["rev-list", "--count", "main..HEAD"]
        ),
        b"1\n"
    );
    assert!(git(&scenario.member_path, &["status", "--porcelain"]).is_empty());
    for _ in 0..2 {
        let cleaned = command(&scenario.env, &["run", "clean"]).unwrap();
        assert_eq!(
            member_cleanup(&cleaned["runs"][0], &scenario.member_id)["removed"],
            true
        );
        assert!(!scenario.member_path.exists());
        assert!(
            !oat_agents::worktree::is_worktree_of(&scenario.repo.path(), &scenario.member_path)
                .unwrap()
        );
        assert_eq!(
            git(&scenario.repo.path(), &["rev-parse", &scenario.branch]),
            saved_commit
        );
        assert_eq!(
            git(
                &scenario.repo.path(),
                &["show", &format!("{}:README.md", scenario.branch)]
            ),
            b"Committed member result.\n"
        );
        assert_eq!(
            git(&scenario.repo.path(), &["rev-parse", "main"]),
            scenario.base_head
        );
    }
    scenario.assert_released_result_preserved();
}

// TC-S3-07: an open Run is outside run clean's allowed lifecycle state.
#[test]
fn clean_rejects_an_open_run_without_changing_work_or_lifecycle_records() {
    let scenario = Scenario::new();
    fs::write(
        scenario.member_path.join("draft.txt"),
        "Work in progress.\n",
    )
    .unwrap();
    let before = SavedWork::capture(&scenario.member_path);
    let run_before = serde_json::to_value(scenario.store.load_run("cleanup").unwrap()).unwrap();
    let dispatch_before = serde_json::to_value(
        scenario
            .store
            .load_dispatch("cleanup", &scenario.member_id)
            .unwrap(),
    )
    .unwrap();
    let log = EventLog::open(&scenario.env);
    let log_before = serde_json::to_value(log.read_run("cleanup").unwrap()).unwrap();
    let tmux_before = scenario.world.tmux_calls();
    let error = command(&scenario.env, &["run", "clean"]).unwrap_err();
    assert_eq!(to_failure(&error).code, codes::RUN_STILL_OPEN);
    scenario.assert_preserved(&before);
    assert_eq!(
        serde_json::to_value(scenario.store.load_run("cleanup").unwrap()).unwrap(),
        run_before
    );
    assert_eq!(
        serde_json::to_value(
            scenario
                .store
                .load_dispatch("cleanup", &scenario.member_id)
                .unwrap()
        )
        .unwrap(),
        dispatch_before
    );
    assert_eq!(
        serde_json::to_value(log.read_run("cleanup").unwrap()).unwrap(),
        log_before
    );
    assert_eq!(scenario.world.tmux_calls(), tmux_before);
}
