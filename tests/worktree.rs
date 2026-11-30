// SPDX-License-Identifier: MIT
// Copyright (c) 2026 oat-agents contributors

//! The worktree module on its own, against real git repositories: how names become branch and
//! directory segments, how references resolve, and when a worktree and its branch may be
//! removed without losing work. Cases are grouped by equivalence class, with the boundaries of
//! each class tested explicitly.

mod common;

use common::TempRepo;
use oat_agents::error::{codes, to_failure};
use oat_agents::worktree::{
    base_contains_branch, branch_name, create_worktree, current_commit, default_branch,
    is_worktree_clean, is_worktree_of, remove_worktree, resolve_commit, sanitize_segment,
    worktree_path, RemovalOutcome,
};
use std::path::{Path, PathBuf};
use std::process::Command;

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git").current_dir(dir).args(args).output().unwrap();
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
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

fn commit_file(dir: &Path, name: &str, contents: &str) -> String {
    std::fs::write(dir.join(name), contents).unwrap();
    git(dir, &["add", name]);
    git(dir, &["commit", "-q", "-m", name]);
    git(dir, &["rev-parse", "HEAD"])
}

/// A linked worktree of `repo` on a fresh branch from `main`, as a Dispatch would get.
fn dispatch_worktree(repo: &TempRepo, launch: &str) -> (PathBuf, String) {
    let path = worktree_path(&repo.path(), "run", launch);
    let branch = branch_name("run", launch);
    create_worktree(&repo.path(), &path, &branch, "main").unwrap();
    (path, branch)
}

fn is_ref_component_safe(segment: &str) -> bool {
    Command::new("git")
        .args(["check-ref-format", &format!("refs/heads/oat/{segment}/x")])
        .status()
        .unwrap()
        .success()
}

// ---- sanitize_segment -------------------------------------------------------------------

#[test]
fn sanitize_keeps_a_segment_that_is_already_safe() {
    for input in ["a", "w1", "glaze-run", "0", "a-b-c-1-2-3"] {
        assert_eq!(sanitize_segment(input), input);
    }
}

#[test]
fn sanitize_lowercases_ascii_letters() {
    assert_eq!(sanitize_segment("ABC"), "abc");
    assert_eq!(sanitize_segment("Glaze-Run-W1"), "glaze-run-w1");
}

#[test]
fn sanitize_collapses_every_run_of_other_characters_to_one_dash() {
    assert_eq!(sanitize_segment("a  b__c//d"), "a-b-c-d");
    assert_eq!(sanitize_segment("a.b:c~d^e?f*g[h\\i"), "a-b-c-d-e-f-g-h-i");
    assert_eq!(sanitize_segment("a---b"), "a-b");
    assert_eq!(sanitize_segment("a\tb\nc"), "a-b-c");
}

#[test]
fn sanitize_trims_dashes_at_either_end() {
    assert_eq!(sanitize_segment("-a"), "a");
    assert_eq!(sanitize_segment("a-"), "a");
    assert_eq!(sanitize_segment("  --a--  "), "a");
}

#[test]
fn sanitize_falls_back_to_run_when_nothing_safe_is_left() {
    // The boundary: zero safe characters, whatever the input length.
    for input in ["", "-", " ", "!!!", "///", "..", "@{", "測試", "🚀"] {
        assert_eq!(sanitize_segment(input), "run", "input {input:?}");
    }
}

#[test]
fn sanitize_drops_non_ascii_letters_but_keeps_ascii_around_them() {
    assert_eq!(sanitize_segment("café"), "caf");
    assert_eq!(sanitize_segment("測試a"), "a");
    assert_eq!(sanitize_segment("a測試b"), "a-b");
    // Non-ASCII digits are not ASCII alphanumerics either.
    assert_eq!(sanitize_segment("١٢٣"), "run");
}

#[test]
fn sanitize_is_idempotent() {
    for input in ["S1 Plugin-Based Core!!", "a__b", "測試a", "", "--x--", "A.B.C"] {
        let once = sanitize_segment(input);
        assert_eq!(sanitize_segment(&once), once, "input {input:?}");
    }
}

#[test]
fn sanitize_output_is_always_a_valid_git_ref_component() {
    let hostile = [
        "..", "a..b", "a.lock", ".hidden", "@", "@{u}", "a b", "~^:?*[\\", "/leading", "trailing/",
        "-", "HEAD", "測試", "a\u{0}b", "   ", "x/../y",
    ];
    for input in hostile {
        let segment = sanitize_segment(input);
        assert!(
            segment.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
            "{input:?} -> {segment:?}"
        );
        assert!(!segment.starts_with('-') && !segment.ends_with('-'), "{input:?} -> {segment:?}");
        assert!(!segment.contains("--"), "{input:?} -> {segment:?}");
        assert!(is_ref_component_safe(&segment), "{input:?} -> {segment:?} is not a valid ref");
    }
}

#[test]
fn sanitize_maps_some_distinct_names_to_the_same_segment() {
    // Not a defect on its own, but it is why two `--name`s a person reads as different can
    // ask for the same branch (see `tests/session_worktree_lifecycle.rs`).
    assert_eq!(sanitize_segment("W1"), sanitize_segment("w1"));
    assert_eq!(sanitize_segment("feature/x"), sanitize_segment("feature-x"));
    assert_eq!(sanitize_segment("測試一"), sanitize_segment("測試二"));
    assert_eq!(sanitize_segment("測試一"), sanitize_segment("run"));
}

// ---- branch_name / worktree_path --------------------------------------------------------

#[test]
fn branch_name_is_oat_run_launch_with_both_parts_sanitized() {
    assert_eq!(branch_name("run-a", "w1"), "oat/run-a/w1");
    assert_eq!(branch_name("Run A", "W 1"), "oat/run-a/w-1");
    assert_eq!(branch_name("", ""), "oat/run/run");
    assert_eq!(branch_name("a/b", "c/d"), "oat/a-b/c-d", "a slash never adds a ref level");
}

#[test]
fn worktree_path_is_a_sibling_of_the_repository() {
    let repo = PathBuf::from("/work/code/project");
    assert_eq!(
        worktree_path(&repo, "Run A", "W1"),
        PathBuf::from("/work/code/project.oat-run-a-w1")
    );
    assert_eq!(worktree_path(&repo, "r", "l").parent(), repo.parent());
}

#[test]
fn worktree_path_for_a_repository_at_the_filesystem_root() {
    // The boundary: no file name and no parent.
    assert_eq!(worktree_path(Path::new("/"), "r", "l"), PathBuf::from("/repo.oat-r-l"));
}

#[test]
fn worktree_paths_of_different_launches_never_coincide() {
    let repo = PathBuf::from("/work/project");
    let a = worktree_path(&repo, "run", "w1");
    let b = worktree_path(&repo, "run", "w2");
    let c = worktree_path(&repo, "run-w1", "x");
    assert_ne!(a, b);
    assert_ne!(a, c);
}

// ---- resolve_commit / current_commit / default_branch -----------------------------------

#[test]
fn resolve_commit_resolves_branches_short_ids_and_relative_references() {
    let repo = TempRepo::new();
    let head = git(&repo.path(), &["rev-parse", "HEAD"]);
    assert_eq!(head.len(), 40);
    assert_eq!(resolve_commit(&repo.path(), "main").unwrap().as_deref(), Some(head.as_str()));
    assert_eq!(resolve_commit(&repo.path(), "HEAD").unwrap().as_deref(), Some(head.as_str()));
    assert_eq!(resolve_commit(&repo.path(), &head[..7]).unwrap().as_deref(), Some(head.as_str()));
    let second = commit_file(&repo.path(), "a.txt", "a\n");
    assert_eq!(resolve_commit(&repo.path(), "HEAD~1").unwrap().as_deref(), Some(head.as_str()));
    assert_eq!(resolve_commit(&repo.path(), "HEAD").unwrap().as_deref(), Some(second.as_str()));
}

#[test]
fn resolve_commit_peels_an_annotated_tag_to_its_commit() {
    let repo = TempRepo::new();
    let head = git(&repo.path(), &["rev-parse", "HEAD"]);
    git(&repo.path(), &["tag", "-a", "v1", "-m", "v1"]);
    let tag_object = git(&repo.path(), &["rev-parse", "v1"]);
    assert_ne!(tag_object, head, "an annotated tag is an object of its own");
    assert_eq!(resolve_commit(&repo.path(), "v1").unwrap().as_deref(), Some(head.as_str()));
}

#[test]
fn resolve_commit_is_none_for_anything_that_is_not_a_commit() {
    let repo = TempRepo::new();
    for reference in ["no-such-branch", "", "HEAD~5", "HEAD^{tree}", "main:README.md"] {
        assert_eq!(resolve_commit(&repo.path(), reference).unwrap(), None, "{reference:?}");
    }
}

#[test]
fn resolve_commit_never_reads_a_reference_as_an_option() {
    let repo = TempRepo::new();
    for reference in ["--help", "-q", "--all", "--git-dir"] {
        assert_eq!(resolve_commit(&repo.path(), reference).unwrap(), None, "{reference:?}");
    }
}

#[test]
fn current_commit_fails_outside_a_repository_and_before_the_first_commit() {
    let plain = tempfile::tempdir().unwrap();
    let failure = to_failure(&current_commit(plain.path()).unwrap_err());
    assert_eq!(failure.code, codes::INTERNAL_ERROR);

    let empty = tempfile::tempdir().unwrap();
    git(empty.path(), &["init", "-q", "-b", "main"]);
    assert!(current_commit(empty.path()).is_err(), "an unborn HEAD names no commit");
}

#[test]
fn default_branch_is_the_checked_out_branch() {
    let repo = TempRepo::new();
    assert_eq!(default_branch(&repo.path()).unwrap(), "main");
    git(&repo.path(), &["checkout", "-q", "-b", "epic/S1-kiln"]);
    assert_eq!(default_branch(&repo.path()).unwrap(), "epic/S1-kiln");
}

#[test]
fn default_branch_falls_back_to_main_on_a_detached_head() {
    let repo = TempRepo::new();
    git(&repo.path(), &["branch", "-m", "main", "trunk"]);
    git(&repo.path(), &["checkout", "-q", "--detach"]);
    // The fallback names a branch this repository does not have; `base_contains_branch`
    // then answers false, so nothing is deleted on its say-so.
    assert_eq!(default_branch(&repo.path()).unwrap(), "main");
    assert!(!base_contains_branch(&repo.path(), "main", "trunk").unwrap());
}

// ---- create_worktree --------------------------------------------------------------------

#[test]
fn create_worktree_checks_out_a_new_branch_at_the_base_commit() {
    let repo = TempRepo::new();
    let base = git(&repo.path(), &["rev-parse", "main"]);
    let (path, branch) = dispatch_worktree(&repo, "w1");
    assert!(path.join("README.md").exists());
    assert_eq!(git(&path, &["rev-parse", "HEAD"]), base);
    assert_eq!(git(&path, &["rev-parse", "--abbrev-ref", "HEAD"]), branch);
    assert!(is_worktree_of(&repo.path(), &path).unwrap());
}

#[test]
fn create_worktree_refuses_a_branch_that_already_exists() {
    let repo = TempRepo::new();
    git(&repo.path(), &["branch", "oat/run/w1", "main"]);
    let path = worktree_path(&repo.path(), "run", "w1");
    let failure = to_failure(&create_worktree(&repo.path(), &path, "oat/run/w1", "main").unwrap_err());
    assert_eq!(failure.code, codes::INTERNAL_ERROR);
    assert!(!path.exists(), "nothing is left on disk");
}

#[test]
fn create_worktree_refuses_a_non_empty_directory_and_leaves_its_contents_alone() {
    let repo = TempRepo::new();
    let path = worktree_path(&repo.path(), "run", "w1");
    std::fs::create_dir_all(&path).unwrap();
    std::fs::write(path.join("keep.txt"), "mine\n").unwrap();
    assert!(create_worktree(&repo.path(), &path, "oat/run/w1", "main").is_err());
    assert_eq!(std::fs::read_to_string(path.join("keep.txt")).unwrap(), "mine\n");
    assert_eq!(std::fs::read_dir(&path).unwrap().count(), 1, "nothing was written into it");
}

/// Known fault: `git worktree add -b` creates the branch before it checks the directory, and
/// `create_worktree` does not undo that when the add fails. The branch it leaves behind makes
/// every later attempt under the same name fail on "branch already exists", even after the
/// directory is cleared.
#[test]
#[ignore = "known fault: a failed create_worktree leaves its new branch behind"]
fn a_failed_create_worktree_leaves_no_branch_behind() {
    let repo = TempRepo::new();
    let path = worktree_path(&repo.path(), "run", "w1");
    std::fs::create_dir_all(&path).unwrap();
    std::fs::write(path.join("keep.txt"), "mine\n").unwrap();
    assert!(create_worktree(&repo.path(), &path, "oat/run/w1", "main").is_err());
    assert!(!branch_exists(&repo.path(), "oat/run/w1"), "the failed add left its branch");

    std::fs::remove_dir_all(&path).unwrap();
    create_worktree(&repo.path(), &path, "oat/run/w1", "main").expect("a retry succeeds");
}

#[test]
fn create_worktree_with_an_unknown_base_creates_neither_branch_nor_directory() {
    let repo = TempRepo::new();
    let path = worktree_path(&repo.path(), "run", "w1");
    assert!(create_worktree(&repo.path(), &path, "oat/run/w1", "no-such-commit").is_err());
    assert!(!path.exists());
    assert!(!branch_exists(&repo.path(), "oat/run/w1"));
}

#[test]
fn the_same_branch_cannot_be_checked_out_in_two_worktrees() {
    let repo = TempRepo::new();
    let (_path, branch) = dispatch_worktree(&repo, "w1");
    let other = worktree_path(&repo.path(), "run", "w2");
    let output = Command::new("git")
        .current_dir(repo.path())
        .args(["worktree", "add", &other.to_string_lossy(), &branch])
        .output()
        .unwrap();
    assert!(!output.status.success(), "git keeps one branch to one worktree");
}

// ---- is_worktree_of / is_worktree_clean -------------------------------------------------

#[test]
fn is_worktree_of_recognises_the_main_and_linked_worktrees() {
    let repo = TempRepo::new();
    let (path, _) = dispatch_worktree(&repo, "w1");
    assert!(is_worktree_of(&repo.path(), &repo.path()).unwrap());
    assert!(is_worktree_of(&repo.path(), &path).unwrap());
}

#[test]
fn is_worktree_of_sees_through_a_symlink() {
    let repo = TempRepo::new();
    let (path, _) = dispatch_worktree(&repo, "w1");
    let link = repo.dir.path().join("link-to-w1");
    std::os::unix::fs::symlink(&path, &link).unwrap();
    assert!(is_worktree_of(&repo.path(), &link).unwrap());
}

#[test]
fn is_worktree_of_rejects_other_directories() {
    let repo = TempRepo::new();
    let other_repo = TempRepo::new();
    let plain = tempfile::tempdir().unwrap();
    assert!(!is_worktree_of(&repo.path(), plain.path()).unwrap());
    assert!(!is_worktree_of(&repo.path(), &other_repo.path()).unwrap());
    assert!(!is_worktree_of(&repo.path(), &repo.path().join("no-such-dir")).unwrap());
    // A subdirectory of a worktree is not itself a worktree.
    std::fs::create_dir_all(repo.path().join("src")).unwrap();
    assert!(!is_worktree_of(&repo.path(), &repo.path().join("src")).unwrap());
}

#[test]
fn is_worktree_clean_is_false_for_every_kind_of_uncommitted_change() {
    let repo = TempRepo::new();
    let (path, _) = dispatch_worktree(&repo, "w1");
    assert!(is_worktree_clean(&path).unwrap());

    std::fs::write(path.join("untracked.txt"), "x").unwrap();
    assert!(!is_worktree_clean(&path).unwrap(), "untracked file");
    std::fs::remove_file(path.join("untracked.txt")).unwrap();

    std::fs::write(path.join("README.md"), "changed\n").unwrap();
    assert!(!is_worktree_clean(&path).unwrap(), "modified tracked file");
    git(&path, &["add", "README.md"]);
    assert!(!is_worktree_clean(&path).unwrap(), "staged change");
    git(&path, &["commit", "-q", "-m", "c"]);
    assert!(is_worktree_clean(&path).unwrap(), "committed");

    std::fs::remove_file(path.join("README.md")).unwrap();
    assert!(!is_worktree_clean(&path).unwrap(), "deleted tracked file");
}

#[test]
fn is_worktree_clean_respects_gitignore() {
    let repo = TempRepo::new();
    commit_file(&repo.path(), ".gitignore", "target/\n");
    let (path, _) = dispatch_worktree(&repo, "w1");
    std::fs::create_dir_all(path.join("target")).unwrap();
    std::fs::write(path.join("target/out.o"), "x").unwrap();
    assert!(is_worktree_clean(&path).unwrap(), "ignored build output is not work to lose");
}

#[test]
fn is_worktree_clean_is_false_outside_a_repository() {
    let plain = tempfile::tempdir().unwrap();
    assert!(!is_worktree_clean(plain.path()).unwrap());
}

// ---- base_contains_branch ---------------------------------------------------------------

#[test]
fn base_contains_a_branch_until_the_branch_moves_ahead() {
    let repo = TempRepo::new();
    let (path, branch) = dispatch_worktree(&repo, "w1");
    assert!(base_contains_branch(&repo.path(), "main", &branch).unwrap(), "same commit");
    commit_file(&path, "work.txt", "work\n");
    assert!(!base_contains_branch(&repo.path(), "main", &branch).unwrap(), "one commit ahead");
    git(&repo.path(), &["merge", "-q", "--ff-only", &branch]);
    assert!(base_contains_branch(&repo.path(), "main", &branch).unwrap(), "merged");
}

#[test]
fn base_contains_branch_is_false_when_either_side_is_missing() {
    let repo = TempRepo::new();
    assert!(!base_contains_branch(&repo.path(), "main", "no-such-branch").unwrap());
    assert!(!base_contains_branch(&repo.path(), "no-such-base", "main").unwrap());
}

// ---- remove_worktree --------------------------------------------------------------------

#[test]
fn removing_a_missing_worktree_is_a_no_op() {
    let repo = TempRepo::new();
    let path = worktree_path(&repo.path(), "run", "never-created");
    let outcome = remove_worktree(&repo.path(), &path, "oat/run/never-created", "main", false).unwrap();
    assert!(matches!(outcome, RemovalOutcome::Removed));
}

#[test]
fn removing_a_clean_worktree_also_deletes_a_branch_the_base_contains() {
    let repo = TempRepo::new();
    let (path, branch) = dispatch_worktree(&repo, "w1");
    let outcome = remove_worktree(&repo.path(), &path, &branch, "main", false).unwrap();
    assert!(matches!(outcome, RemovalOutcome::Removed));
    assert!(!path.exists());
    assert!(!branch_exists(&repo.path(), &branch));
    assert!(!is_worktree_of(&repo.path(), &path).unwrap());
}

#[test]
fn removing_a_worktree_keeps_a_branch_with_commits_the_base_never_saw() {
    let repo = TempRepo::new();
    let (path, branch) = dispatch_worktree(&repo, "w1");
    let work = commit_file(&path, "work.txt", "work\n");
    let outcome = remove_worktree(&repo.path(), &path, &branch, "main", false).unwrap();
    assert!(matches!(outcome, RemovalOutcome::Removed));
    assert!(!path.exists());
    assert!(branch_exists(&repo.path(), &branch), "the branch carries the only copy of the work");
    assert_eq!(git(&repo.path(), &["rev-parse", &branch]), work);
}

#[test]
fn a_dirty_worktree_is_kept_with_its_reason() {
    for (label, dirty) in [
        ("modified", &(|p: &Path| std::fs::write(p.join("README.md"), "changed\n").unwrap()) as &dyn Fn(&Path)),
        ("untracked", &|p: &Path| std::fs::write(p.join("new.txt"), "new\n").unwrap()),
    ] {
        let repo = TempRepo::new();
        let (path, branch) = dispatch_worktree(&repo, "w1");
        dirty(&path);
        let outcome = remove_worktree(&repo.path(), &path, &branch, "main", false).unwrap();
        match outcome {
            RemovalOutcome::Kept { reason } => assert!(reason.contains("uncommitted"), "{label}: {reason}"),
            RemovalOutcome::Removed => panic!("{label}: a dirty worktree was removed"),
        }
        assert!(path.exists(), "{label}");
        assert!(branch_exists(&repo.path(), &branch), "{label}");
        assert!(is_worktree_of(&repo.path(), &path).unwrap(), "{label}");
    }
}

#[test]
fn force_removes_a_dirty_worktree_but_still_keeps_unmerged_commits() {
    let repo = TempRepo::new();
    let (path, branch) = dispatch_worktree(&repo, "w1");
    let work = commit_file(&path, "work.txt", "work\n");
    std::fs::write(path.join("README.md"), "uncommitted\n").unwrap();
    let outcome = remove_worktree(&repo.path(), &path, &branch, "main", true).unwrap();
    assert!(matches!(outcome, RemovalOutcome::Removed));
    assert!(!path.exists());
    assert_eq!(git(&repo.path(), &["rev-parse", &branch]), work, "--force drops edits, not commits");
}

#[test]
fn removing_one_worktree_leaves_its_siblings_alone() {
    let repo = TempRepo::new();
    let (w1, b1) = dispatch_worktree(&repo, "w1");
    let (w2, b2) = dispatch_worktree(&repo, "w2");
    remove_worktree(&repo.path(), &w1, &b1, "main", false).unwrap();
    assert!(!w1.exists());
    assert!(w2.join("README.md").exists());
    assert!(branch_exists(&repo.path(), &b2));
    assert!(is_worktree_of(&repo.path(), &w2).unwrap());
}

/// Known fault: when a worktree's directory is already gone (deleted by hand, or by a crashed
/// tool), `remove_worktree` reports `Removed` without pruning git's record of it or deleting the
/// merged branch, so launching again under the same name fails on "branch already exists".
#[test]
#[ignore = "known fault: a vanished worktree directory leaves its branch and a prunable entry behind"]
fn removing_a_worktree_whose_directory_vanished_frees_its_name() {
    let repo = TempRepo::new();
    let (path, branch) = dispatch_worktree(&repo, "w1");
    std::fs::remove_dir_all(&path).unwrap();

    let outcome = remove_worktree(&repo.path(), &path, &branch, "main", false).unwrap();
    assert!(matches!(outcome, RemovalOutcome::Removed));
    assert!(
        !git(&repo.path(), &["worktree", "list", "--porcelain"]).contains(&branch),
        "git still lists the vanished worktree"
    );
    assert!(!branch_exists(&repo.path(), &branch), "the merged branch is left behind");
    create_worktree(&repo.path(), &path, &branch, "main").expect("the name is free again");
}
