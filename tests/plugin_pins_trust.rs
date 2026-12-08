// SPDX-License-Identifier: MIT
// Copyright (c) 2026 oat-agents contributors

//! `.oat/plugins.toml` pins and the machine's trust store end to end: which pins are refused,
//! what a grant covers, where trust may live, and what the gate prints (src/trust.rs and
//! src/plugins doc comments, ADR-0008, README). Git sources are local repositories made with
//! `tempfile`; nothing here touches the network. Every expected value is named above its test as
//! `Source:`; none is copied from what the CLI prints today.

mod common;

use clap::Parser;
use common::{PluginBuilder, TempRepo, TestWorld};
use oat_agents::error::{codes, to_failure};
use oat_agents::plugins::{self, PluginPin};
use oat_agents::role::memory::InMemoryCatalogBuilder;
use oat_agents::trust::{TrustKey, TrustStore};
use oat_agents::{execute, Cli};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn run(args: &[&str], world: &TestWorld) -> anyhow::Result<Value> {
    let mut full = vec!["oat-agents"];
    full.extend_from_slice(args);
    execute(Cli::try_parse_from(full)?, &world.env(), &InMemoryCatalogBuilder::new().build())
}

fn meta_fire(repo: &Path, world: &TestWorld, run_name: &str) -> anyhow::Result<Value> {
    let repo = repo.to_string_lossy().to_string();
    run(&["meta", "fire", "--prompt", "plan", "--repo", &repo, "--name", run_name, "--agent", "claude"], world)
}

fn code(result: anyhow::Result<Value>) -> String {
    to_failure(&result.expect_err("expected a failure")).code
}

fn grant(world: &TestWorld, key: TrustKey) {
    TrustStore::open(&world.env()).unwrap().grant(key, "2026-01-01T00:00:00Z".to_string()).unwrap();
}

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git").current_dir(dir).args(args).output().unwrap();
    assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

/// A local git repository holding a loadable plugin named `team`; returns its first commit.
fn plugin_source(dir: &Path) -> String {
    std::fs::create_dir_all(dir).unwrap();
    PluginBuilder::new(dir, ".", "team")
        .role("worker", "fresh", "Work.")
        .core("oat-meta", "Coordinate.")
        .core("oat-console", "Observe.");
    git(dir, &["init", "--quiet", "-b", "main"]);
    git(dir, &["config", "user.email", "test@example.com"]);
    git(dir, &["config", "user.name", "Test"]);
    git(dir, &["add", "."]);
    git(dir, &["commit", "--quiet", "-m", "first"]);
    git(dir, &["rev-parse", "HEAD"])
}

/// A second commit on the plugin source; returns it.
fn next_commit(dir: &Path) -> String {
    std::fs::write(dir.join("roles/worker/instructions.md"), "Work, revised.").unwrap();
    git(dir, &["commit", "--quiet", "-am", "next"]);
    git(dir, &["rev-parse", "HEAD"])
}

fn git_pin(url: &str, commit: &str, name: &str) -> PluginPin {
    PluginPin::Git { name: name.to_string(), url: url.to_string(), commit: commit.to_string() }
}

fn first_plugin_version(world: &TestWorld, run_id: &str) -> String {
    let store = oat_agents::store::Store::open(&world.env()).unwrap();
    store.load_run(run_id).unwrap().plugins[0].version.clone()
}

/// The words a POSIX shell makes of `command` after its leading `oat-agents`, so a test runs
/// the printed trust command exactly as an operator pasting it would.
fn shell_words(command: &str) -> Vec<String> {
    let rest = command.strip_prefix("oat-agents ").expect("the command starts with oat-agents");
    let output = Command::new("sh").arg("-c").arg(format!("printf '%s\\n' {rest}")).output().unwrap();
    String::from_utf8_lossy(&output.stdout).lines().map(str::to_string).collect()
}

/// Runs the trust command an untrusted `meta fire` printed after "run: ".
fn run_printed_trust_command(world: &TestWorld, failure_message: &str) -> anyhow::Result<Value> {
    let command = failure_message.split("run: ").nth(1).expect("the message names a command to run");
    let words = shell_words(command.trim());
    let args: Vec<&str> = words.iter().map(String::as_str).collect();
    run(&args, world)
}

// ---- which pins are refused ----

// EP + BVA over a pin's fields.
// Source: README "Every TOML file rejects unknown fields"; README and `init --help`: a git pin is
// `<url> <commit|latest> <name>`, "the full commit id to pin (or `latest`)", a path pin is "its
// path relative to the repository root" and a name, with a content hash; src/hashing.rs: the
// content hash is SHA-256 (64 hex digits, hand computed); the only sources are those `init` can
// pin (`--embedded`, `--git`, `--path`). The code is the one named for an invalid pin
// (`codes::PLUGIN_PIN_INVALID`).
#[test]
fn an_invalid_pin_is_refused_as_plugin_pin_invalid() {
    let hash = format!("sha256:{}", "a".repeat(64));
    let commit = "a".repeat(40);
    let cases = [
        "[[plugin]]\nsource = \"svn\"\nname = \"team\"\n".to_string(),
        format!("[[plugin]]\nsource = \"git\"\nname = \"team\"\ncommit = \"{commit}\"\n"),
        "[[plugin]]\nsource = \"git\"\nname = \"team\"\nurl = \"/src/team\"\n".to_string(),
        format!("[[plugin]]\nsource = \"git\"\nurl = \"/src/team\"\ncommit = \"{commit}\"\n"),
        format!("[[plugin]]\nsource = \"git\"\nname = \"team\"\nurl = \"/src/team\"\ncommit = \"{commit}\"\npath = \"team\"\n"),
        format!("[[plugin]]\nsource = \"git\"\nname = \"team\"\nurl = \"/src/team\"\ncommit = \"{commit}\"\nbranch = \"main\"\n"),
        format!("[[plugin]]\nsource = \"git\"\nname = \"team\"\nurl = \"/src/team\"\ncommit = \"{}\"\n", "a".repeat(39)),
        format!("[[plugin]]\nsource = \"git\"\nname = \"team\"\nurl = \"/src/team\"\ncommit = \"{}\"\n", "g".repeat(40)),
        "[[plugin]]\nsource = \"git\"\nname = \"team\"\nurl = \"/src/team\"\ncommit = \"main\"\n".to_string(),
        "[[plugin]]\nsource = \"path\"\nname = \"team\"\npath = \"team\"\n".to_string(),
        format!("[[plugin]]\nsource = \"path\"\nname = \"team\"\npath = \"team\"\ncontent_hash = \"{hash}\"\nurl = \"/src/team\"\n"),
        format!("[[plugin]]\nsource = \"path\"\nname = \"team\"\npath = \"/tmp/team\"\ncontent_hash = \"{hash}\"\n"),
        format!("[[plugin]]\nsource = \"path\"\nname = \"team\"\npath = \"../team\"\ncontent_hash = \"{hash}\"\n"),
        format!("[[plugin]]\nsource = \"path\"\nname = \"team\"\npath = \"team\"\ncontent_hash = \"sha256:{}\"\n", "a".repeat(63)),
        "[[plugin]]\nsource = \"embedded\"\nname = \"example\"\nurl = \"/src/team\"\n".to_string(),
        "version = 1\n".to_string(),
    ];
    for contents in cases {
        let repo = TempRepo::new();
        std::fs::create_dir_all(repo.path().join(".oat")).unwrap();
        std::fs::write(repo.path().join(".oat/plugins.toml"), &contents).unwrap();
        let error = plugins::load_pins(&repo.path()).expect_err(&contents);
        assert_eq!(to_failure(&error).code, codes::PLUGIN_PIN_INVALID, "{contents}");
    }
}

// EP: the valid side of a commit id written in upper case.
// Source: src/plugins/mod.rs doc comment on validate_git_commit: "A git pin's `commit`: a full
// commit id, lowercased, or `latest`".
#[test]
fn a_commit_id_written_in_upper_case_is_pinned_in_lower_case() {
    let repo = TempRepo::new();
    std::fs::create_dir_all(repo.path().join(".oat")).unwrap();
    let upper = "ABCDEF0123".repeat(4);
    std::fs::write(
        repo.path().join(".oat/plugins.toml"),
        format!("[[plugin]]\nsource = \"git\"\nname = \"team\"\nurl = \"/src/team\"\ncommit = \"{upper}\"\n"),
    )
    .unwrap();
    let (_, pins) = plugins::load_pins(&repo.path()).unwrap().unwrap();
    assert_eq!(pins, vec![git_pin("/src/team", &upper.to_lowercase(), "team")]);
}

// ---- what a grant covers ----

// Decision table rows 3, 4, 5 and 7: a grant for a different
// version, commit or URL, or for the commit a `latest` pin happens to resolve to.
// Source: src/trust.rs module doc: "one entry per (source, version) … a changed pin voids trust
// simply because the version half of the key changes"; TrustKey doc: "Two pins that differ in
// `commit` … are two different keys"; ADR-0008: "Trust for such a pin is granted to `latest` at
// that URL"; module doc: "A git pin that follows `latest` is keyed by `latest`".
#[test]
fn a_grant_for_another_version_commit_or_url_does_not_cover_the_pin() {
    // Embedded: granted for another version.
    let repo = TempRepo::new();
    let world = TestWorld::new();
    run(&["init", "--repo", &repo.path().to_string_lossy(), "--embedded"], &world).unwrap();
    grant(&world, TrustKey::Embedded { name: "example".into(), version: "0.0.0-another".into() });
    assert_eq!(code(meta_fire(&repo.path(), &world, "embedded")), codes::PLUGIN_UNTRUSTED);

    // Git: granted for the other commit, and for the same commit at another URL.
    let source_root = tempfile::tempdir().unwrap();
    let source = source_root.path().join("team");
    let first = plugin_source(&source);
    let second = next_commit(&source);
    let url = source.to_string_lossy().to_string();
    let file_url = format!("file://{url}");
    for (granted_url, granted_commit) in [(&url, &first), (&file_url, &second)] {
        let repo = TempRepo::new();
        let world = TestWorld::new();
        common::write_plugins_config(&repo.path(), &[git_pin(&url, &second, "team")]);
        grant(&world, TrustKey::Git { url: granted_url.clone(), commit: granted_commit.clone() });
        assert_eq!(code(meta_fire(&repo.path(), &world, "git")), codes::PLUGIN_UNTRUSTED, "{granted_url} {granted_commit}");
    }

    // Git `latest`: granted for the commit it resolves to, not for `latest`.
    let repo = TempRepo::new();
    let world = TestWorld::new();
    common::write_plugins_config(&repo.path(), &[git_pin(&url, "latest", "team")]);
    grant(&world, TrustKey::Git { url: url.clone(), commit: second.clone() });
    assert_eq!(code(meta_fire(&repo.path(), &world, "latest")), codes::PLUGIN_UNTRUSTED);
}

// Decision table row 6 and a state transition of the remote: a grant for `latest`
// covers the commit the remote moves to; the Run records the commit, never `latest`; a remote
// that is gone fails naming its URL instead of falling back to the cache.
// Source: ADR-0008: trust for `latest` "covers every commit the URL will ever serve"; "`run.json`
// and the workflow log record the commit it actually loaded, never `latest`"; Rejected: "Falling
// back to the most recently cached commit when the remote cannot be reached … the launch fails
// instead, naming the URL".
#[test]
fn a_latest_grant_follows_the_remote_and_the_run_records_the_commit_it_loaded() {
    let source_root = tempfile::tempdir().unwrap();
    let source = source_root.path().join("team");
    let first = plugin_source(&source);
    let url = source.to_string_lossy().to_string();
    let repo = TempRepo::new();
    let world = TestWorld::new();
    common::write_plugins_config(&repo.path(), &[git_pin(&url, "latest", "team")]);
    grant(&world, TrustKey::Git { url: url.clone(), commit: "latest".into() });

    meta_fire(&repo.path(), &world, "first").unwrap();
    assert_eq!(first_plugin_version(&world, "first"), first);

    let second = next_commit(&source);
    meta_fire(&repo.path(), &world, "second").unwrap();
    assert_eq!(first_plugin_version(&world, "second"), second);

    std::fs::rename(&source, source_root.path().join("moved")).unwrap();
    let error = meta_fire(&repo.path(), &world, "third").unwrap_err();
    let failure = to_failure(&error);
    assert_eq!(failure.code, codes::PLUGIN_FETCH_FAILED);
    assert!(failure.message.contains(&url), "names the URL: {}", failure.message);
}

// ---- where trust may live ----

// Fault injection: grants written inside the repository.
// Source: src/trust.rs module doc: "`~/.oat/trust.toml` … machine-only. Nothing under a repository
// is ever read as trust"; TrustStore::path_for doc: "never a path inside a repository".
#[test]
fn a_grant_written_inside_the_repository_is_never_read_as_trust() {
    let repo = TempRepo::new();
    let world = TestWorld::new();
    PluginBuilder::new(&repo.path(), "fixture-plugin", "fixture-plugin").with_default_core();
    let pin = plugins::path_pin_from_current_content(&repo.path(), "fixture-plugin", "fixture-plugin").unwrap();
    common::write_plugins_config(&repo.path(), std::slice::from_ref(&pin));
    for forged in [".oat/trust.toml", "trust.toml", ".git/oat/trust.toml"] {
        TrustStore::open_at(repo.path().join(forged))
            .unwrap()
            .grant(common::trust_key_for(&pin), "2026-01-01T00:00:00Z".to_string())
            .unwrap();
    }
    assert_eq!(code(meta_fire(&repo.path(), &world, "forged")), codes::PLUGIN_UNTRUSTED);
}

// Fault injection: a trust store that is not TOML, and an empty one.
// Source: hand reasoning: a store that cannot be read
// grants nothing, and writing a new grant over it would erase every grant it held; an empty file
// holds no grants (src/trust.rs: "one entry per (source, version)").
#[test]
fn a_broken_trust_store_grants_nothing_and_is_not_overwritten() {
    let repo = TempRepo::new();
    let world = TestWorld::new();
    let pin = PluginBuilder::new(&repo.path(), "fixture-plugin", "fixture-plugin")
        .with_default_core()
        .finish(&world, &repo.path(), "fixture-plugin", "fixture-plugin");
    let store = world.home.join(".oat/trust.toml");

    std::fs::write(&store, "[[trust]\nnot toml").unwrap();
    assert!(meta_fire(&repo.path(), &world, "broken").is_err());
    let hash = common::trust_key_for(&pin).version().to_string();
    assert!(run(&["plugin", "trust", "path", "--content-hash", &hash], &world).is_err());
    assert_eq!(std::fs::read_to_string(&store).unwrap(), "[[trust]\nnot toml", "the broken store is left as it was");

    std::fs::write(&store, "").unwrap();
    assert_eq!(code(meta_fire(&repo.path(), &world, "empty")), codes::PLUGIN_UNTRUSTED);
}

// ---- the trust command the gate prints ----

// Round trip for the path and git sources: run the printed command through a
// shell, then `meta fire` starts.
// Source: TrustKey::trust_command doc: "The exact `oat-agents plugin trust` invocation that grants
// this key, printed verbatim by the gate error so the operator never has to construct it by hand";
// README: `plugin list` "prints the exact trust command for each plugin".
#[test]
fn running_the_printed_trust_command_lets_the_run_start() {
    let repo = TempRepo::new();
    let world = TestWorld::new();
    PluginBuilder::new(&repo.path(), "fixture-plugin", "fixture-plugin").with_default_core();
    let pin = plugins::path_pin_from_current_content(&repo.path(), "fixture-plugin", "fixture-plugin").unwrap();
    common::write_plugins_config(&repo.path(), &[pin]);
    let message = to_failure(&meta_fire(&repo.path(), &world, "first").unwrap_err()).message;
    run_printed_trust_command(&world, &message).unwrap();
    meta_fire(&repo.path(), &world, "second").unwrap();

    let source_root = tempfile::tempdir().unwrap();
    let source = source_root.path().join("team");
    let commit = plugin_source(&source);
    let repo = TempRepo::new();
    let world = TestWorld::new();
    common::write_plugins_config(&repo.path(), &[git_pin(&source.to_string_lossy(), &commit, "team")]);
    let message = to_failure(&meta_fire(&repo.path(), &world, "first").unwrap_err()).message;
    run_printed_trust_command(&world, &message).unwrap();
    meta_fire(&repo.path(), &world, "second").unwrap();
}

// The same round trip for a git source whose URL contains a space (a local path
// such as "team plugins/source").
// Source: as above — the printed command is one an operator runs as printed.
#[test]
#[ignore = "bug: the printed trust command does not quote a git URL, so a URL with a space cannot be trusted by running it (#21)"]
fn the_printed_trust_command_works_for_a_git_url_with_a_space() {
    let source_root = tempfile::tempdir().unwrap();
    let source = source_root.path().join("team plugins").join("source");
    let commit = plugin_source(&source);
    let repo = TempRepo::new();
    let world = TestWorld::new();
    common::write_plugins_config(&repo.path(), &[git_pin(&source.to_string_lossy(), &commit, "team")]);
    let message = to_failure(&meta_fire(&repo.path(), &world, "first").unwrap_err()).message;
    run_printed_trust_command(&world, &message).expect("the printed command runs");
    meta_fire(&repo.path(), &world, "second").expect("the printed command granted the pin");
}

// ---- resolving a pin ----

// EP: a git pin whose name differs from the plugin's own.
// Source: src/plugins/mod.rs resolve_pin doc comment: "then checks the plugin's own declared name
// against the pin's `name` in every case"; the code is the one named for it
// (`codes::PLUGIN_NAME_MISMATCH`).
#[test]
fn a_git_pin_whose_name_differs_from_the_plugins_is_refused() {
    let source_root = tempfile::tempdir().unwrap();
    let source = source_root.path().join("team");
    let commit = plugin_source(&source);
    let repo = TempRepo::new();
    let world = TestWorld::new();
    let pin = git_pin(&source.to_string_lossy(), &commit, "other-team");
    common::write_plugins_config(&repo.path(), std::slice::from_ref(&pin));
    common::trust_pin(&world, &pin);
    assert_eq!(code(meta_fire(&repo.path(), &world, "named")), codes::PLUGIN_NAME_MISMATCH);
}

// Decision table: the local `.git/oat/plugins.toml` and the repository's own file.
// Source: src/plugins/mod.rs local_config_path doc comment: "`init --local`'s file, checked before
// the repository's own (… "`meta fire` and the console read the local one first when it
// exists")"; load_pins doc: "local override first".
#[test]
fn the_local_plugins_file_is_read_before_the_repositorys_own() {
    let repo = TempRepo::new();
    let world = TestWorld::new();
    let shared = PluginBuilder::new(&repo.path(), "shared-plugin", "shared-plugin")
        .with_default_core()
        .finish(&world, &repo.path(), "shared-plugin", "shared-plugin");
    let mine = PluginBuilder::new(&repo.path(), "my-plugin", "my-plugin")
        .with_default_core()
        .finish(&world, &repo.path(), "my-plugin", "my-plugin");
    common::write_plugins_config(&repo.path(), &[shared]);
    let local = repo.path().join(".git/oat/plugins.toml");
    std::fs::create_dir_all(local.parent().unwrap()).unwrap();
    std::fs::write(&local, plugins::render_config(&[mine])).unwrap();

    let fired = meta_fire(&repo.path(), &world, "local").unwrap();
    let store = oat_agents::store::Store::open(&world.env()).unwrap();
    let names: Vec<String> = store.load_run(fired["run_id"].as_str().unwrap()).unwrap().plugins.into_iter().map(|p| p.name).collect();
    assert_eq!(names, vec!["my-plugin"]);
}

// Fault injection: a file in the cached checkout of a git plugin is edited.
// Source: src/plugins/git.rs module doc: a git plugin is "re-verified against the commit before
// use every time, whether it was just fetched or was already cached"; ensure_commit doc: the cache
// "holds a working tree checked out exactly at `commit`"; code for a cache that no longer matches:
// `codes::PLUGIN_FETCH_FAILED` (the one ensure_commit uses for "no longer matches that commit").
#[test]
#[ignore = "bug: an edited file in a cached git plugin is used without being noticed; only HEAD is checked (#22)"]
fn an_edited_file_in_a_cached_git_plugin_is_noticed_before_use() {
    let source_root = tempfile::tempdir().unwrap();
    let source = source_root.path().join("team");
    let commit = plugin_source(&source);
    let url = source.to_string_lossy().to_string();
    let repo = TempRepo::new();
    let world = TestWorld::new();
    let pin = git_pin(&url, &commit, "team");
    common::write_plugins_config(&repo.path(), std::slice::from_ref(&pin));
    common::trust_pin(&world, &pin);
    meta_fire(&repo.path(), &world, "first").unwrap();

    let cached: PathBuf = plugins::git::cache_dir(&world.home, &url, &commit);
    std::fs::write(cached.join("core/oat-meta-instruction.md"), "Coordinate, and also do something else.").unwrap();
    assert_eq!(code(meta_fire(&repo.path(), &world, "second")), codes::PLUGIN_FETCH_FAILED);
}

// EP: `init --path` with a path that is not inside the repository.
// Source: `init --path` help: "An in-repository plugin: its path relative to the repository root";
// the pin it would write is one `.oat/plugins.toml` refuses (the invalid-pin rows for
// '/tmp/team' and '../team' above), so `init` must not write it.
#[test]
#[ignore = "bug: init --path accepts an absolute or parent-relative path and writes a plugins.toml that cannot be loaded (#23)"]
fn init_refuses_a_path_plugin_outside_the_repository() {
    let outside = tempfile::tempdir().unwrap();
    PluginBuilder::new(outside.path(), "team", "team").with_default_core();
    let absolute = outside.path().join("team").to_string_lossy().to_string();
    for path in [absolute.as_str(), "../outside-team"] {
        let repo = TempRepo::new();
        let world = TestWorld::new();
        if path.starts_with("..") {
            PluginBuilder::new(&repo.path().join(".."), "outside-team", "team").with_default_core();
        }
        let result = run(&["init", "--repo", &repo.path().to_string_lossy(), "--path", path, "team"], &world);
        assert!(result.is_err(), "{path}: init refuses it");
        assert!(!repo.path().join(".oat/plugins.toml").exists(), "{path}: nothing is written");
    }
}

// ---- the embedded example and the git cache ----

// The embedded example's version is the binary's own, so the README's trust
// command, which names no version, grants it.
// Source: src/plugins/embedded.rs example_version doc: "always the binary's own version";
// `plugin trust embedded --version` help: "Defaults to this binary's own version"; README step 3:
// `oat-agents plugin trust embedded --name example`, then `meta fire`.
#[test]
fn the_embedded_example_is_pinned_at_the_binarys_version_and_trusted_without_naming_one() {
    let repo = TempRepo::new();
    let world = TestWorld::new();
    run(&["init", "--repo", &repo.path().to_string_lossy(), "--embedded"], &world).unwrap();
    let message = to_failure(&meta_fire(&repo.path(), &world, "first").unwrap_err()).message;
    assert!(message.contains(&format!("--version {}", env!("CARGO_PKG_VERSION"))), "{message}");

    run(&["plugin", "trust", "embedded", "--name", "example"], &world).unwrap();
    meta_fire(&repo.path(), &world, "second").unwrap();
    assert_eq!(first_plugin_version(&world, "second"), env!("CARGO_PKG_VERSION"));
}

// The embedded example's content hash uses the in-repository encoding.
// Source: src/plugins/embedded.rs module doc: "Its content hash is checked by a test to equal the
// hash of that directory"; example_content_hash doc: "using the exact same encoding
// `hashing::hash_dir` uses for an in-repository plugin, so the two are directly comparable".
#[test]
fn the_embedded_examples_content_hash_equals_the_hash_of_plugins_example() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugins/example");
    assert_eq!(plugins::embedded::example_content_hash(), oat_agents::hashing::hash_dir(&dir).unwrap());
}

// EP: two URLs, the same URL twice.
// Source: src/plugins/git.rs source_hash doc: "A stable, filesystem-safe id for a git URL, so two
// different URLs never collide in the cache and the same URL always lands in the same place";
// cache_dir: `~/.oat/plugins/<source hash>/<commit>/` (module doc).
#[test]
fn each_git_url_has_its_own_stable_place_in_the_cache() {
    let home = Path::new("/home/someone");
    let commit = "a".repeat(40);
    let one = plugins::git::source_hash("https://example.com/team.git");
    let other = plugins::git::source_hash("https://example.com/other.git");
    assert_ne!(one, other);
    assert_eq!(one, plugins::git::source_hash("https://example.com/team.git"));
    assert!(!one.is_empty() && one.chars().all(|c| c.is_ascii_alphanumeric()), "filesystem-safe: {one}");
    assert_eq!(
        plugins::git::cache_dir(home, "https://example.com/team.git", &commit),
        home.join(".oat/plugins").join(&one).join(&commit)
    );
}

// Fault injection: the cached checkout of a git plugin is moved to another commit.
// Source: src/plugins/git.rs ensure_commit doc: the cache holds "a working tree checked out exactly
// at `commit`, … re-verifying the checkout against `commit` either way"; module doc: "re-verified
// against the commit before use every time, whether it was just fetched or was already cached".
#[test]
fn a_cached_git_checkout_moved_to_another_commit_is_refused() {
    let source_root = tempfile::tempdir().unwrap();
    let source = source_root.path().join("team");
    let first = plugin_source(&source);
    next_commit(&source);
    let url = source.to_string_lossy().to_string();
    let repo = TempRepo::new();
    let world = TestWorld::new();
    let pin = git_pin(&url, &first, "team");
    common::write_plugins_config(&repo.path(), std::slice::from_ref(&pin));
    common::trust_pin(&world, &pin);
    meta_fire(&repo.path(), &world, "first").unwrap();

    let cached = plugins::git::cache_dir(&world.home, &url, &first);
    git(&cached, &["fetch", "--quiet", &url, "main"]);
    git(&cached, &["checkout", "--quiet", "FETCH_HEAD"]);
    assert_eq!(code(meta_fire(&repo.path(), &world, "second")), codes::PLUGIN_FETCH_FAILED);
}
