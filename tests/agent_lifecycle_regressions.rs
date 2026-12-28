// SPDX-License-Identifier: MIT
// Copyright (c) 2026 oat-agents contributors

#![cfg(unix)]

mod common;

use clap::Parser;
use common::{PluginBuilder, TempRepo, TestWorld};
use oat_agents::concurrency::Queue;
use oat_agents::environment::{Environment, TestEnvironment};
use oat_agents::error::{codes, to_failure};
use oat_agents::event_log::EventLog;
use oat_agents::role::memory::InMemoryCatalogBuilder;
use oat_agents::store::{Settlement, Store};
use oat_agents::{Cli, execute, worktree};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;

fn command(env: &dyn Environment, args: &[&str]) -> anyhow::Result<Value> {
    let mut argv = vec!["oat-agents"];
    argv.extend_from_slice(args);
    let cli = Cli::try_parse_from(argv)?;
    execute(cli, env, &InMemoryCatalogBuilder::new().build())
}

struct Scenario {
    repo: TempRepo,
    world: TestWorld,
    env: TestEnvironment,
    store: Store,
    run_id: String,
}

impl Scenario {
    fn new() -> Self {
        let repo = TempRepo::new();
        let world = TestWorld::new();
        PluginBuilder::new(&repo.path(), "fixture-plugin", "fixture-plugin")
            .role("unlimited", "existing", "Inspect the repository.")
            .role("limited", "existing", "Inspect the repository.")
            .max_concurrent("limited", 1)
            .role("fresh", "fresh", "Work in a new worktree.")
            .with_default_core()
            .finish(&world, &repo.path(), "fixture-plugin", "fixture-plugin");
        let run_id = "regression".to_string();
        let env = world.env().with_var("OAT_RUN_ID", &run_id);
        command(
            &env,
            &[
                "meta",
                "fire",
                "--repo",
                &repo.path().to_string_lossy(),
                "--name",
                &run_id,
                "--prompt",
                "test lifecycle failures",
                "--agent",
                "claude",
            ],
        )
        .expect("the normal meta launch must work before injecting any failure");
        let store = Store::open(&env).unwrap();
        let run = store.load_run(&run_id).unwrap();
        assert!(run.is_open());
        assert!(!run.role_limits.contains_key("unlimited"));
        assert_eq!(run.role_limits["limited"], 1);
        Self {
            repo,
            world,
            env,
            store,
            run_id,
        }
    }

    fn fire(&self, env: &dyn Environment, role: &str, name: &str) -> anyhow::Result<Value> {
        let repo_path = self.repo.path().to_string_lossy().into_owned();
        let mut args = vec![
            "role",
            "fire",
            role,
            "--name",
            name,
            "--prompt",
            "test work",
        ];
        if role != "fresh" {
            args.extend(["--from", &repo_path]);
        }
        command(env, &args)
    }

    fn close(&self) {
        // Finish the positive-control member before closure so the limited role has free capacity.
        for dispatch in self.store.list_dispatches(&self.run_id) {
            if dispatch.role != "oat-meta" {
                command(
                    &self.env,
                    &[
                        "dispatch",
                        "done",
                        "--dispatch",
                        &dispatch.id,
                        "--outcome",
                        "succeeded",
                        "--report",
                        "control completed",
                    ],
                )
                .unwrap();
                command(
                    &self.env,
                    &["dispatch", "release", "--dispatch", &dispatch.id],
                )
                .unwrap();
            }
        }
        let receipt = command(&self.env, &["meta", "finish"]).unwrap();
        assert!(receipt["closed_at"].is_string());
        assert!(!self.store.load_run(&self.run_id).unwrap().is_open());
        assert!(
            Queue::for_run(&self.store, &self.run_id)
                .waiting()
                .unwrap()
                .is_empty()
        );
    }

    fn new_sessions(&self) -> usize {
        self.world
            .tmux_calls()
            .iter()
            .filter(|call| call.split_whitespace().any(|arg| arg == "new-session"))
            .count()
    }
}

fn rejects_closed_run(result: &anyhow::Result<Value>) -> bool {
    match result {
        Err(error) => to_failure(error).message.to_lowercase().contains("closed"),
        Ok(_) => false,
    }
}

// TC-AL-01: a closed Run must reject an otherwise valid unlimited-role request.
#[test]
#[ignore = "bug: a closed Run still launches a role without a limit (#29)"]
fn a_closed_run_rejects_an_unlimited_role_without_launching() {
    let scenario = Scenario::new();
    // Existing-start roles keep this case independent of whether finish removed the meta worktree.
    scenario
        .fire(&scenario.env, "unlimited", "control")
        .unwrap();
    scenario.close();
    let before_dispatches = scenario.store.list_dispatches(&scenario.run_id).len();
    let before_sessions = scenario.new_sessions();
    let result = scenario.fire(&scenario.env, "unlimited", "after-close");
    let after_dispatches = scenario.store.list_dispatches(&scenario.run_id).len();
    let after_sessions = scenario.new_sessions();
    let waiting = Queue::for_run(&scenario.store, &scenario.run_id)
        .waiting()
        .unwrap();
    let observed = json!({
        "request_ok": result.is_ok(),
        "new_dispatches": after_dispatches - before_dispatches,
        "new_session_calls": after_sessions - before_sessions,
        "waiting": waiting.len(),
        "run_open": scenario.store.load_run(&scenario.run_id).unwrap().is_open(),
    });
    eprintln!("TC-AL-01 observed: {observed}");
    assert!(
        rejects_closed_run(&result)
            && before_dispatches == after_dispatches
            && before_sessions == after_sessions
            && waiting.is_empty(),
        "closed Run must reject before launch or enqueue; observed: {observed}"
    );
}

// TC-AL-02: even a role with free capacity must not be queued after Run closure.
#[test]
#[ignore = "bug: a closed Run still queues a limited role and leaves it waiting (#29)"]
fn a_closed_run_rejects_a_limited_role_without_leaving_a_stuck_queue() {
    let scenario = Scenario::new();
    scenario.fire(&scenario.env, "limited", "control").unwrap();
    scenario.close();
    let queue = Queue::for_run(&scenario.store, &scenario.run_id);
    assert_eq!(queue.active("limited").unwrap(), 0);
    let before_dispatches = scenario.store.list_dispatches(&scenario.run_id).len();
    let before_sessions = scenario.new_sessions();
    let result = scenario.fire(&scenario.env, "limited", "after-close");
    let waiting_after_fire = queue.waiting().unwrap().len();
    command(&scenario.env, &["run", "wait", "--timeout-ms", "0"]).unwrap();
    let waiting_after_wait = queue.waiting().unwrap().len();
    let observed = json!({
        "request_ok": result.is_ok(),
        "queued": result.as_ref().ok().and_then(|value| value["queued"].as_bool()),
        "active": queue.active("limited").unwrap(),
        "waiting_after_fire": waiting_after_fire,
        "waiting_after_wait": waiting_after_wait,
        "run_open": scenario.store.load_run(&scenario.run_id).unwrap().is_open(),
    });
    eprintln!("TC-AL-02 observed: {observed}");
    assert!(
        rejects_closed_run(&result)
            && waiting_after_fire == 0
            && waiting_after_wait == 0
            && scenario.store.list_dispatches(&scenario.run_id).len() == before_dispatches
            && scenario.new_sessions() == before_sessions,
        "closed Run must reject instead of accepting an unlaunchable queue entry; observed: {observed}"
    );
}

// TC-AL-03: a failed new-session must roll back a worktree and branch created by this launch.
#[test]
#[ignore = "bug: a failed session start leaves its worktree and branch behind (#5)"]
fn a_failed_tmux_launch_removes_its_fresh_worktree_and_branch_and_allows_retry() {
    let scenario = Scenario::new();
    let failing_tmux = scenario.world.scratch.path().join("fail-new-session.sh");
    fs::write(
        &failing_tmux,
        concat!(
            "#!/bin/sh\n",
            "for arg in \"$@\"; do\n",
            "  if [ \"$arg\" = new-session ]; then\n",
            "    echo injected_new_session_failure >&2\n",
            "    exit 23\n",
            "  fi\n",
            "done\n",
            "exit 0\n",
        ),
    )
    .unwrap();
    fs::set_permissions(&failing_tmux, fs::Permissions::from_mode(0o755)).unwrap();
    let failing_env = scenario
        .world
        .env()
        .with_var("OAT_RUN_ID", &scenario.run_id)
        .with_var(
            "OAT_TMUX_COMMAND",
            failing_tmux.to_string_lossy().into_owned(),
        );
    let path = worktree::worktree_path(&scenario.repo.path(), &scenario.run_id, "retryable");
    let branch = worktree::branch_name(&scenario.run_id, "retryable");
    assert!(!path.exists());
    assert!(
        !worktree::run_git(
            &scenario.repo.path(),
            &[
                "show-ref",
                "--verify",
                "--quiet",
                &format!("refs/heads/{branch}")
            ]
        )
        .unwrap()
        .status
        .success()
    );
    let before_dispatches = scenario.store.list_dispatches(&scenario.run_id).len();
    let error = scenario
        .fire(&failing_env, "fresh", "retryable")
        .unwrap_err();
    let failure = to_failure(&error);
    assert_eq!(failure.code, codes::INTERNAL_ERROR);
    assert!(
        failure.message.contains("injected_new_session_failure"),
        "unexpected injection result: {failure}"
    );
    let worktree_remains = path.exists();
    let registered = worktree::is_worktree_of(&scenario.repo.path(), &path).unwrap();
    let branch_remains = worktree::run_git(
        &scenario.repo.path(),
        &[
            "show-ref",
            "--verify",
            "--quiet",
            &format!("refs/heads/{branch}"),
        ],
    )
    .unwrap()
    .status
    .success();
    let recorded_after_failure =
        scenario.store.list_dispatches(&scenario.run_id).len() - before_dispatches;
    let retry = scenario.fire(&scenario.env, "fresh", "retryable");
    let observed = json!({
        "initial_error_code": failure.code,
        "worktree_remains": worktree_remains,
        "registered_worktree_remains": registered,
        "branch_remains": branch_remains,
        "new_dispatch_records_after_failure": recorded_after_failure,
        "same_name_retry_ok": retry.is_ok(),
    });
    eprintln!("TC-AL-03 observed: {observed}");
    assert!(
        !worktree_remains
            && !registered
            && !branch_remains
            && recorded_after_failure == 0
            && retry.is_ok(),
        "failed launch must leave no fresh worktree/branch and permit retry; observed: {observed}"
    );
}

// TC-AL-04: after repairing inbox storage, the failed completion report must be resendable.
#[test]
#[ignore = "bug: a completion report cannot be sent again after an inbox write failure (#30)"]
fn a_completion_report_can_be_retried_after_an_inbox_write_failure() {
    let scenario = Scenario::new();
    let member = scenario
        .fire(&scenario.env, "unlimited", "reporter")
        .unwrap();
    let dispatch_id = member["dispatch_id"].as_str().unwrap();
    let member_env = scenario
        .world
        .env()
        .with_var("OAT_RUN_ID", &scenario.run_id)
        .with_var("OAT_DISPATCH_ID", dispatch_id);
    let inbox = scenario.store.root().join(&scenario.run_id).join("inbox");
    let saved_inbox = inbox.with_file_name("inbox.saved");
    assert_eq!(fs::read_dir(&inbox).unwrap().count(), 0);
    fs::rename(&inbox, &saved_inbox).unwrap();
    // A file where a directory is required fails even when tests run as root; no chmod assumption.
    fs::write(&inbox, "injected inbox obstruction").unwrap();
    let report = "The completed report must reach the meta-agent after retry.";
    let args = [
        "dispatch",
        "done",
        "--outcome",
        "succeeded",
        "--report",
        report,
    ];
    let first = command(&member_env, &args);
    // Always repair the injected obstruction before checking the result or retrying.
    fs::remove_file(&inbox).unwrap();
    fs::rename(&saved_inbox, &inbox).unwrap();
    let initial_failure = to_failure(&first.unwrap_err());
    assert_eq!(initial_failure.code, codes::INTERNAL_ERROR);
    let settled_after_error = scenario
        .store
        .load_dispatch(&scenario.run_id, dispatch_id)
        .unwrap()
        .is_settled();
    let retry = command(&member_env, &args);
    let retry_error_code = retry.as_ref().err().map(|error| to_failure(error).code);
    let delivery = command(
        &scenario.env,
        &["run", "wait", "--ack", "--timeout-ms", "0"],
    )
    .unwrap();
    let messages = delivery["messages"].as_array().cloned().unwrap_or_default();
    let record = scenario
        .store
        .load_dispatch(&scenario.run_id, dispatch_id)
        .unwrap();
    let exits: Vec<_> = EventLog::open(&scenario.env)
        .read_run(&scenario.run_id)
        .unwrap()
        .into_iter()
        .filter(|entry| {
            entry.event == "agent_exit" && entry.dispatch_id.as_deref() == Some(dispatch_id)
        })
        .collect();
    let observed = json!({
        "initial_error_code": initial_failure.code,
        "settled_after_error": settled_after_error,
        "retry_ok": retry.is_ok(),
        "retry_error_code": retry_error_code,
        "completion_messages": messages.len(),
        "settlement_events": exits.len(),
    });
    eprintln!("TC-AL-04 observed: {observed}");
    assert!(
        retry.is_ok()
            && messages.len() == 1
            && messages[0]["kind"] == "member_done"
            && messages[0]["dispatch_id"] == dispatch_id
            && messages[0]["message"] == report
            && record.settled == Some(Settlement::Succeeded)
            && record.report.as_deref() == Some(report)
            && exits.len() == 1,
        "repairing the inbox must allow a consistent, single report delivery; observed: {observed}"
    );
}
