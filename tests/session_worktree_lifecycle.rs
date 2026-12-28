// SPDX-License-Identifier: MIT
// Copyright (c) 2026 oat-agents contributors

//! A Dispatch's worktree and session through the CLI, from `role fire` to `run clean`: each
//! Dispatch is isolated in its own worktree and branch, a name that asks for a branch already
//! taken is refused, and releasing or cleaning removes exactly what it should and keeps any
//! work that has not reached the base.

mod common;

use clap::Parser;
use common::{TempRepo, TestWorld};
use oat_agents::environment::TestEnvironment;
use oat_agents::error::{codes, to_failure};
use oat_agents::role::memory::{InMemoryCatalog, InMemoryCatalogBuilder};
use oat_agents::role::{CoreRole, CoreRoleDefinition};
use oat_agents::{execute, Cli};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// `role fire` reads its roles from the Run's plugin snapshot; this catalog only has to carry
/// the core roles `meta fire` needs.
fn catalog() -> InMemoryCatalog {
    let core = |text: &str| CoreRoleDefinition {
        instructions: text.to_string(),
        models: BTreeMap::new(),
        skills: Vec::new(),
        backend: None,
    };
    InMemoryCatalogBuilder::new()
        .with_core_role(CoreRole::Meta, core("Coordinate."))
        .with_core_role(CoreRole::Console, core("Observe."))
        .build()
}

fn cli(args: &[&str]) -> Cli {
    let mut full = vec!["oat-agents"];
    full.extend_from_slice(args);
    Cli::try_parse_from(full).unwrap()
}

fn ok(env: &TestEnvironment, args: &[&str]) -> Value {
    execute(cli(args), env, &catalog()).unwrap_or_else(|e| panic!("{args:?}: {e:#}"))
}

fn fails(env: &TestEnvironment, args: &[&str]) -> oat_agents::error::CliFailure {
    to_failure(&execute(cli(args), env, &catalog()).expect_err(&format!("{args:?} should fail")))
}

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git").current_dir(dir).args(args).output().unwrap();
    assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn branch_exists(repo: &Path, branch: &str) -> bool {
    Command::new("git")
        .current_dir(repo)
        .args(["show-ref", "--verify", "--quiet", &format!("refs/heads/{branch}")])
        .status()
        .unwrap()
        .success()
}

/// A repository with the pottery plugin (a fresh `worker`, an existing-worktree `reviewer`) and
/// one open Run named `run_name`.
struct Fixture {
    repo: TempRepo,
    world: TestWorld,
    run: String,
    meta_worktree: PathBuf,
}

impl Fixture {
    fn new(run_name: &str) -> Self {
        let repo = TempRepo::new();
        let world = TestWorld::new();
        common::install_pottery_plugin(&world, &repo.path());
        let meta = ok(
            &world.env(),
            &["meta", "fire", "--prompt", "plan", "--repo", &repo.path().to_string_lossy(), "--name", run_name, "--agent", "claude"],
        );
        let meta_worktree = PathBuf::from(meta["worktree"].as_str().unwrap());
        Self { repo, world, run: run_name.to_string(), meta_worktree }
    }

    fn env(&self) -> TestEnvironment {
        self.world.env().with_var("OAT_RUN_ID", &self.run)
    }

    fn fire_worker(&self, name: &str) -> Value {
        ok(&self.env(), &["role", "fire", "worker", "--name", name, "--prompt", "do work"])
    }

    fn finish(&self) {
        ok(&self.env(), &["meta", "finish", "--run", &self.run]);
    }

    fn log_events(&self) -> Vec<String> {
        let shown = ok(&self.env(), &["log", "show", "--run", &self.run, "--format", "json"]);
        shown["entries"].as_array().unwrap().iter().map(|e| e["event"].as_str().unwrap().to_string()).collect()
    }

    /// Points the Run at a tmux stand-in whose behaviour is the given shell `case` body; every
    /// call is still appended to the world's tmux log.
    fn env_with_tmux(&self, case_body: &str) -> TestEnvironment {
        let script = self.world.scratch.path().join("scripted-tmux.sh");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"{}\"\ncase \"$*\" in\n{case_body}\nesac\nexit 0\n",
                self.world.tmux_log.display()
            ),
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        self.env().with_var("OAT_TMUX_COMMAND", script.to_string_lossy().to_string())
    }
}

fn path_of(value: &Value, key: &str) -> PathBuf {
    PathBuf::from(value[key].as_str().unwrap_or_else(|| panic!("no {key} in {value}")))
}

// ---- isolation --------------------------------------------------------------------------

#[test]
fn two_fresh_dispatches_get_their_own_worktrees_and_branches() {
    let f = Fixture::new("iso");
    let w1 = f.fire_worker("w1");
    let w2 = f.fire_worker("w2");
    let (p1, p2) = (path_of(&w1, "worktree"), path_of(&w2, "worktree"));

    assert_ne!(p1, p2);
    assert_ne!(p1, f.meta_worktree);
    assert_eq!(w1["branch"], "oat/iso/w1");
    assert_eq!(w2["branch"], "oat/iso/w2");
    assert_eq!(git(&p1, &["rev-parse", "--abbrev-ref", "HEAD"]), "oat/iso/w1");
    assert_eq!(git(&p2, &["rev-parse", "--abbrev-ref", "HEAD"]), "oat/iso/w2");

    std::fs::write(p1.join("only-in-w1.txt"), "w1's work\n").unwrap();
    git(&p1, &["add", "."]);
    git(&p1, &["commit", "-q", "-m", "w1 work"]);
    assert!(!p2.join("only-in-w1.txt").exists(), "w2 does not see w1's files");
    assert!(!f.meta_worktree.join("only-in-w1.txt").exists(), "nor does the meta-agent");
    assert!(!f.repo.path().join("only-in-w1.txt").exists(), "nor the repository's checkout");
}

#[test]
fn a_fresh_dispatch_starts_from_the_meta_agent_s_current_commit_not_the_base() {
    let f = Fixture::new("base");
    std::fs::write(f.meta_worktree.join("PLAN.md"), "the plan\n").unwrap();
    git(&f.meta_worktree, &["add", "."]);
    git(&f.meta_worktree, &["commit", "-q", "-m", "plan"]);
    let meta_head = git(&f.meta_worktree, &["rev-parse", "HEAD"]);
    assert_ne!(meta_head, git(&f.repo.path(), &["rev-parse", "main"]));

    let worker = path_of(&f.fire_worker("w1"), "worktree");
    assert_eq!(git(&worker, &["rev-parse", "HEAD"]), meta_head);
    assert!(worker.join("PLAN.md").exists());
}

#[test]
fn a_dispatch_s_session_starts_in_its_own_worktree_under_its_hash_id() {
    let f = Fixture::new("sess");
    let w1 = f.fire_worker("w1");
    let session = w1["session"].as_str().unwrap();
    let worktree = w1["worktree"].as_str().unwrap();
    let new_session = f
        .world
        .tmux_calls()
        .into_iter()
        .find(|c| c.contains("new-session") && c.contains(session))
        .expect("the session was started");
    assert!(new_session.contains(&format!("-c {worktree}")), "{new_session}");
    assert!(new_session.contains(&format!("OAT_WORKTREE={worktree}")), "{new_session}");
    assert!(new_session.contains(&format!("OAT_DISPATCH_ID={}", w1["dispatch_id"].as_str().unwrap())));
    assert!(session.starts_with("oat_worker-") && session.ends_with("-w1"), "{session}");
}

// ---- branch conflicts -------------------------------------------------------------------

#[test]
fn firing_the_same_name_twice_is_refused_and_the_first_dispatch_is_untouched() {
    let f = Fixture::new("dup");
    let first = path_of(&f.fire_worker("w1"), "worktree");
    std::fs::write(first.join("in-progress.txt"), "unsaved work\n").unwrap();

    let failure = fails(&f.env(), &["role", "fire", "worker", "--name", "w1", "--prompt", "again"]);
    assert!(failure.message.contains("oat/dup/w1"), "{}", failure.message);
    assert_eq!(std::fs::read_to_string(first.join("in-progress.txt")).unwrap(), "unsaved work\n");
    assert_eq!(git(&first, &["rev-parse", "--abbrev-ref", "HEAD"]), "oat/dup/w1");
}

#[test]
fn names_that_differ_only_in_case_or_punctuation_ask_for_the_same_branch() {
    let f = Fixture::new("norm");
    let first = f.fire_worker("Feature/X");
    assert_eq!(first["branch"], "oat/norm/feature-x");
    // A second name a person reads as different collides with the first.
    assert!(execute(cli(&["role", "fire", "worker", "--name", "feature-x", "--prompt", "p"]), &f.env(), &catalog()).is_err());
    assert!(execute(cli(&["role", "fire", "worker", "--name", "FEATURE_X", "--prompt", "p"]), &f.env(), &catalog()).is_err());
    assert!(path_of(&first, "worktree").exists());
}

/// Known fault: two `--name`s that sanitize to the same segment (`W1`/`w1`, or any two names
/// written only in non-ASCII letters, which all become `run`) are only discovered when
/// `git worktree add` fails, and surface as an `internal_error` carrying git's raw message.
#[test]
#[ignore = "known fault: a colliding --name surfaces as git's internal_error, not a refusal"]
fn a_name_that_normalizes_onto_a_used_one_is_refused_clearly() {
    let f = Fixture::new("cjk");
    let first = f.fire_worker("測試一");
    assert_eq!(first["branch"], "oat/cjk/run", "a non-ASCII name falls back to `run`");
    let failure = fails(&f.env(), &["role", "fire", "worker", "--name", "測試二", "--prompt", "p"]);
    assert_ne!(failure.code, codes::INTERNAL_ERROR, "{failure:?}");
    assert!(failure.message.contains("測試二"), "the refusal names what was asked for: {}", failure.message);
}

// ---- dispatch release -------------------------------------------------------------------

#[test]
fn release_ends_the_session_saves_its_screen_and_keeps_the_worktree() {
    let f = Fixture::new("rel");
    let w1 = f.fire_worker("w1");
    let id = w1["dispatch_id"].as_str().unwrap();
    let session = w1["session"].as_str().unwrap();
    let env = f.env_with_tmux("*capture-pane*) printf 'last screen of w1\\n';;");

    let released = ok(&env, &["dispatch", "release", "--dispatch", id]);
    assert_eq!(released["released"], true);
    assert!(released["worktree"].is_null(), "no removal was asked for");
    assert!(path_of(&w1, "worktree").exists());

    let calls = f.world.tmux_calls();
    let killed_at = calls.iter().position(|c| c.contains("kill-session") && c.contains(session)).expect("killed");
    let captured_at = calls.iter().position(|c| c.contains("capture-pane") && c.contains(session)).expect("captured");
    assert!(captured_at < killed_at, "the screen is saved before the session ends");

    let shown = ok(&env, &["dispatch", "show", "--dispatch", id]);
    assert_eq!(shown["alive"], false);
    assert!(shown["dispatch"]["released_at"].is_string());
    let read = ok(&env, &["dispatch", "read", "--dispatch", id, "--source", "terminal"]);
    assert_eq!(read["text"], "last screen of w1\n");
}

#[test]
fn release_of_a_session_that_already_ended_does_not_kill_anything() {
    let f = Fixture::new("gone");
    let w1 = f.fire_worker("w1");
    let id = w1["dispatch_id"].as_str().unwrap();
    let env = f.env_with_tmux("*has-session*) exit 1;;");
    let before = f.world.tmux_calls().len();
    ok(&env, &["dispatch", "release", "--dispatch", id]);
    let after: Vec<String> = f.world.tmux_calls().into_iter().skip(before).collect();
    assert!(after.iter().all(|c| !c.contains("kill-session") && !c.contains("capture-pane")), "{after:?}");
}

#[test]
fn release_with_remove_worktree_removes_only_that_dispatch_s_worktree() {
    let f = Fixture::new("relrm");
    let w1 = f.fire_worker("w1");
    let w2 = f.fire_worker("w2");
    let released = ok(
        &f.env(),
        &["dispatch", "release", "--dispatch", w1["dispatch_id"].as_str().unwrap(), "--remove-worktree"],
    );
    assert_eq!(released["worktree"]["removed"], true);
    assert!(!path_of(&w1, "worktree").exists());
    assert!(!branch_exists(&f.repo.path(), "oat/relrm/w1"), "nothing on it the base lacks");
    assert!(path_of(&w2, "worktree").exists());
    assert!(branch_exists(&f.repo.path(), "oat/relrm/w2"));
    assert!(f.meta_worktree.exists());
    assert!(f.log_events().contains(&"worktree_removed".to_string()));
}

#[test]
fn release_with_remove_worktree_keeps_a_dirty_worktree_but_still_releases() {
    let f = Fixture::new("reldirty");
    let w1 = f.fire_worker("w1");
    let p1 = path_of(&w1, "worktree");
    std::fs::write(p1.join("draft.txt"), "not committed\n").unwrap();
    let id = w1["dispatch_id"].as_str().unwrap();

    let released = ok(&f.env(), &["dispatch", "release", "--dispatch", id, "--remove-worktree"]);
    assert_eq!(released["released"], true);
    assert_eq!(released["worktree"]["removed"], false);
    assert!(released["worktree"]["kept_reason"].as_str().unwrap().contains("uncommitted"));
    assert!(p1.join("draft.txt").exists());
    assert!(!f.log_events().contains(&"worktree_removed".to_string()));
}

/// Known fault: a role that starts in an existing worktree (`--from`) records that worktree as
/// its own, so releasing it with `--remove-worktree` removes the worktree of the Dispatch it
/// borrowed from — here the meta-agent's, while the meta-agent is still working in it.
#[test]
#[ignore = "known fault: releasing a --from Dispatch removes the worktree it borrowed"]
fn releasing_a_dispatch_that_borrowed_a_worktree_never_removes_it() {
    let f = Fixture::new("borrow");
    let meta = f.meta_worktree.to_string_lossy().to_string();
    let reviewer = ok(&f.env(), &["role", "fire", "reviewer", "--from", &meta, "--prompt", "review"]);
    ok(
        &f.env(),
        &["dispatch", "release", "--dispatch", reviewer["dispatch_id"].as_str().unwrap(), "--remove-worktree"],
    );
    assert!(f.meta_worktree.exists(), "the meta-agent's worktree was removed by the reviewer's release");
    assert!(branch_exists(&f.repo.path(), "oat/borrow/meta"));
}

// ---- failed launches --------------------------------------------------------------------

#[test]
fn a_failed_session_start_reports_tmux_s_error() {
    let f = Fixture::new("nosess");
    let env = f.env_with_tmux("*new-session*) echo 'server exited unexpectedly' >&2; exit 1;;");
    let failure = fails(&env, &["role", "fire", "worker", "--name", "w1", "--prompt", "p"]);
    assert_eq!(failure.code, codes::INTERNAL_ERROR);
    assert!(failure.message.contains("server exited unexpectedly"), "{}", failure.message);
}

/// Known fault: `launch_dispatch` removes the fresh worktree it was given when skills fail to
/// materialize (ticket §6.2 rule 3, "nothing is left half-prepared"), but not when the tmux
/// session fails to start. No Dispatch is recorded, so `run clean` never finds the worktree,
/// and the branch blocks a retry under the same name.
#[test]
#[ignore = "known fault: a failed session start leaves its worktree and branch behind"]
fn a_failed_session_start_leaves_no_worktree_or_branch_behind() {
    let f = Fixture::new("orphan");
    let env = f.env_with_tmux("*new-session*) exit 1;;");
    assert!(execute(cli(&["role", "fire", "worker", "--name", "w1", "--prompt", "p"]), &env, &catalog()).is_err());

    let expected = oat_agents::worktree::worktree_path(&f.repo.path(), "orphan", "w1");
    assert!(!expected.exists(), "orphaned worktree at {}", expected.display());
    assert!(!branch_exists(&f.repo.path(), "oat/orphan/w1"), "orphaned branch");
    f.fire_worker("w1"); // a retry with a working tmux succeeds
}

// ---- run clean --------------------------------------------------------------------------

#[test]
fn run_clean_refuses_an_open_run_and_touches_nothing() {
    let f = Fixture::new("open");
    let w1 = f.fire_worker("w1");
    let failure = fails(&f.env(), &["run", "clean", "--run", "open"]);
    assert_eq!(failure.code, codes::RUN_STILL_OPEN);
    assert!(path_of(&w1, "worktree").exists());
    assert!(f.meta_worktree.exists());
}

#[test]
fn run_clean_needs_a_run() {
    let world = TestWorld::new();
    let failure = to_failure(&execute(cli(&["run", "clean"]), &world.env(), &catalog()).unwrap_err());
    assert_eq!(failure.code, codes::RUN_NOT_BOUND);
}

fn cleanup_entry<'a>(cleanup: &'a Value, dispatch: &Value) -> &'a Value {
    cleanup["dispatches"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["dispatch_id"] == dispatch["dispatch_id"])
        .unwrap_or_else(|| panic!("{dispatch} not in {cleanup}"))
}

#[test]
fn meta_finish_removes_every_clean_worktree_and_its_merged_branch() {
    let f = Fixture::new("done");
    let w1 = f.fire_worker("w1");
    let w2 = f.fire_worker("w2");
    let finished = ok(&f.env(), &["meta", "finish", "--run", "done"]);

    let cleaned = finished["cleanup"]["dispatches"].as_array().unwrap();
    assert_eq!(cleaned.len(), 3, "the meta-agent and both workers: {finished}");
    assert!(cleaned.iter().all(|d| d["removed"] == true), "{finished}");
    for path in [path_of(&w1, "worktree"), path_of(&w2, "worktree"), f.meta_worktree.clone()] {
        assert!(!path.exists(), "{} survived", path.display());
    }
    for branch in ["oat/done/w1", "oat/done/w2", "oat/done/meta"] {
        assert!(!branch_exists(&f.repo.path(), branch), "{branch} survived");
    }
    assert_eq!(f.log_events().iter().filter(|e| *e == "worktree_removed").count(), 3);
    assert_eq!(git(&f.repo.path(), &["worktree", "list", "--porcelain"]).matches("worktree ").count(), 1);
}

#[test]
fn meta_finish_keeps_a_dirty_worktree_for_run_clean_force() {
    let f = Fixture::new("dirty");
    let w1 = f.fire_worker("w1");
    let p1 = path_of(&w1, "worktree");
    std::fs::write(p1.join("draft.txt"), "not committed\n").unwrap();

    let finished = ok(&f.env(), &["meta", "finish", "--run", "dirty"]);
    let entry = cleanup_entry(&finished["cleanup"], &w1);
    assert_eq!(entry["removed"], false);
    assert!(entry["kept_reason"].as_str().unwrap().contains("uncommitted"));
    assert!(p1.join("draft.txt").exists());
    assert!(!f.meta_worktree.exists(), "the clean meta worktree went regardless");

    let cleaned = ok(&f.env(), &["run", "clean", "--run", "dirty"]);
    assert_eq!(cleanup_entry(&cleaned["runs"][0], &w1)["removed"], false, "still not forced");
    assert!(p1.join("draft.txt").exists());

    let forced = ok(&f.env(), &["run", "clean", "--run", "dirty", "--force"]);
    assert_eq!(cleanup_entry(&forced["runs"][0], &w1)["removed"], true);
    assert!(!p1.exists());
}

#[test]
fn cleanup_keeps_the_branch_of_work_the_base_never_saw() {
    let f = Fixture::new("unmerged");
    let w1 = f.fire_worker("w1");
    let p1 = path_of(&w1, "worktree");
    std::fs::write(p1.join("feature.txt"), "done\n").unwrap();
    git(&p1, &["add", "."]);
    git(&p1, &["commit", "-q", "-m", "feature"]);
    let work = git(&p1, &["rev-parse", "HEAD"]);
    std::fs::write(p1.join("scratch.txt"), "uncommitted\n").unwrap();

    ok(&f.env(), &["meta", "finish", "--run", "unmerged"]);
    ok(&f.env(), &["run", "clean", "--run", "unmerged", "--force"]);
    assert!(!p1.exists());
    assert!(branch_exists(&f.repo.path(), "oat/unmerged/w1"), "even --force keeps unmerged commits");
    assert_eq!(git(&f.repo.path(), &["rev-parse", "oat/unmerged/w1"]), work);
}

#[test]
fn run_clean_all_cleans_closed_runs_and_skips_open_ones() {
    let repo = TempRepo::new();
    let world = TestWorld::new();
    common::install_pottery_plugin(&world, &repo.path());
    let fire = |name: &str| {
        let meta = ok(
            &world.env(),
            &["meta", "fire", "--prompt", "p", "--repo", &repo.path().to_string_lossy(), "--name", name, "--agent", "claude"],
        );
        let path = path_of(&meta, "worktree");
        // Dirty, so `meta finish` keeps it and only `run clean --force` can remove it.
        std::fs::write(path.join("draft.txt"), "x\n").unwrap();
        path
    };
    let closed = fire("closed-run");
    let open = fire("open-run");
    ok(&world.env(), &["meta", "finish", "--run", "closed-run"]);
    assert!(closed.exists());

    let cleaned = ok(&world.env(), &["run", "clean", "--all", "--force"]);
    let runs: Vec<&str> = cleaned["runs"].as_array().unwrap().iter().map(|r| r["run_id"].as_str().unwrap()).collect();
    assert_eq!(runs, ["closed-run"]);
    assert!(!closed.exists());
    assert!(open.join("draft.txt").exists(), "an open Run is never cleaned");
}

#[test]
fn run_clean_after_finish_is_harmless() {
    let f = Fixture::new("twice");
    let w1 = f.fire_worker("w1");
    f.finish();
    let again = ok(&f.env(), &["run", "clean", "--run", "twice"]);
    assert!(again["runs"][0]["dispatches"].as_array().unwrap().iter().all(|d| d["removed"] == true));
    assert!(!path_of(&w1, "worktree").exists());
}

/// Known fault: `remove_worktree` answers `Removed` for a worktree that is already gone, and
/// `clean_run` logs `worktree_removed` for it every time, so the workflow log records removals
/// that never happened — one per Dispatch for each `run clean` after `meta finish`.
#[test]
#[ignore = "known fault: cleaning an already-cleaned Run logs worktree_removed again"]
fn each_worktree_removal_is_logged_once() {
    let f = Fixture::new("logonce");
    f.fire_worker("w1");
    f.finish();
    ok(&f.env(), &["run", "clean", "--run", "logonce"]);
    ok(&f.env(), &["run", "clean", "--run", "logonce"]);
    let removals = f.log_events().iter().filter(|e| *e == "worktree_removed").count();
    assert_eq!(removals, 2, "the meta-agent's and w1's, once each");
}

/// Known fault: `meta finish` removes every clean worktree but ends only the meta-agent's
/// session. A member Dispatch that was never released keeps its tmux session running in a
/// directory that no longer exists, and nothing records that it is still there.
#[test]
#[ignore = "known fault: meta finish removes a live member's worktree and leaves its session running"]
fn finishing_a_run_never_leaves_a_live_session_in_a_removed_worktree() {
    let f = Fixture::new("leak");
    let w1 = f.fire_worker("w1");
    let session = w1["session"].as_str().unwrap();
    assert!(oat_agents::session::tmux::Tmux::from_env(&f.env()).session_alive(session).unwrap());

    f.finish();
    let worktree_gone = !path_of(&w1, "worktree").exists();
    let session_ended = f.world.tmux_calls().iter().any(|c| c.contains("kill-session") && c.contains(session));
    assert!(
        !worktree_gone || session_ended,
        "w1's worktree was removed while its session was left running"
    );
}
