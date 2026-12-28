// SPDX-License-Identifier: MIT
// Copyright (c) 2026 oat-agents contributors

//! A repository's `.oat/roles.toml` end to end through the CLI: what it refuses, how its
//! limits, backends and models combine with a plugin's defaults, and that a Run keeps what it
//! started with (docs/plugins.md ".oat/roles.toml", ADR-0006, ADR-0007). Every expected value is
//! named above its test as `Source:`; none is copied from what the CLI prints today.

mod common;

use clap::Parser;
use common::{PluginBuilder, TempRepo, TestWorld};
use oat_agents::error::{codes, to_failure};
use oat_agents::role::memory::InMemoryCatalogBuilder;
use oat_agents::role::repository::LaunchSettings;
use oat_agents::role::{Backend, ModelSetting};
use oat_agents::{execute, Cli};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

/// A repository with one trusted plugin: `worker` (plugin limit 3, a model on each backend) and
/// `reviewer` (no limit, no model).
struct Workshop {
    repo: TempRepo,
    world: TestWorld,
}

impl Workshop {
    fn new() -> Self {
        let repo = TempRepo::new();
        let world = TestWorld::new();
        PluginBuilder::new(&repo.path(), "fixture-plugin", "fixture-plugin")
            .role("worker", "fresh", "Throw the pots.")
            .max_concurrent("worker", 3)
            .role_toml(
                "worker",
                "[model.claude]\nmodel = \"plugin-claude\"\nreasoning_effort = \"plugin-effort\"\n\
                 [model.codex]\nmodel = \"plugin-codex\"\n",
            )
            .role("reviewer", "fresh", "Check the pots.")
            .core("oat-meta", "Coordinate the workshop.")
            .core("oat-console", "Observe the workshop.")
            .finish(&world, &repo.path(), "fixture-plugin", "fixture-plugin");
        Self { repo, world }
    }

    fn path(&self) -> PathBuf {
        self.repo.path()
    }

    fn roles_toml(&self, contents: &str) {
        std::fs::write(self.path().join(".oat/roles.toml"), contents).unwrap();
    }

    fn run(&self, args: &[&str], env: &dyn oat_agents::environment::Environment) -> anyhow::Result<Value> {
        let mut full = vec!["oat-agents"];
        full.extend_from_slice(args);
        execute(Cli::try_parse_from(full).unwrap(), env, &InMemoryCatalogBuilder::new().build())
    }

    fn meta_fire(&self, run: &str, extra: &[&str]) -> anyhow::Result<Value> {
        let repo = self.path().to_string_lossy().to_string();
        let mut args = vec!["meta", "fire", "--prompt", "plan", "--repo", &repo, "--name", run];
        args.extend_from_slice(extra);
        self.run(&args, &self.world.env())
    }

    fn role_fire(&self, run: &str, role: &str, name: &str, extra: &[&str]) -> Value {
        let env = self.world.env().with_var("OAT_RUN_ID", run);
        let mut args = vec!["role", "fire", role, "--name", name, "--prompt", "throw a pot"];
        args.extend_from_slice(extra);
        self.run(&args, &env).unwrap_or_else(|e| panic!("role fire {role}: {e}"))
    }

    /// The model and effort a launch was recorded with.
    fn launched_model(&self, launched: &Value) -> (Option<String>, Option<String>) {
        let store = oat_agents::store::Store::open(&self.world.env()).unwrap();
        let dispatch = store
            .load_dispatch(launched["run_id"].as_str().unwrap(), launched["dispatch_id"].as_str().unwrap())
            .unwrap();
        (dispatch.model, dispatch.effort)
    }

    /// No Run record, no branch besides `main`, no tmux call.
    fn assert_nothing_created(&self, case: &str) {
        let store = oat_agents::store::Store::open(&self.world.env()).unwrap();
        assert!(store.list_run_ids().unwrap_or_default().is_empty(), "{case}: no Run is recorded");
        let branches = Command::new("git")
            .current_dir(self.path())
            .args(["branch", "--format=%(refname:short)"])
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&branches.stdout).trim(), "main", "{case}: no branch is created");
        assert!(self.world.tmux_calls().is_empty(), "{case}: no session is started");
    }
}

fn some(value: &str) -> Option<String> {
    Some(value.to_string())
}

// ---- what .oat/roles.toml refuses ----

// EP + BVA: every kind of setting the file refuses, each checked for the code
// and for nothing having been created.
// Source: docs/plugins.md ".oat/roles.toml": "A table naming a role no plugin of the Run supplies,
// an unknown field, a limit of `0` or a limit on a core role refuses the Run with
// `role_limits_invalid`, and an unknown backend with `role_settings_invalid`, before anything is
// created. A repository cannot lift a plugin's limit to "none"; it can only set a number."
// The guide names no code for a value that is not a number or a file that is not TOML, so those
// two rows check only the refusal and that nothing was created.
#[test]
fn every_refused_setting_stops_the_run_before_anything_is_created() {
    let cases: [(&str, Option<&str>); 8] = [
        ("[worker]\nmax_concurrent = 0\n", Some(codes::ROLE_LIMITS_INVALID)),
        ("[oat-console]\nmax_concurrent = 1\n", Some(codes::ROLE_LIMITS_INVALID)),
        ("[ghost]\nbackend = \"codex\"\n", Some(codes::ROLE_LIMITS_INVALID)),
        ("[worker]\nmax_concurency = 2\n", Some(codes::ROLE_LIMITS_INVALID)),
        ("[worker.model.claude]\ntemperature = 1\n", Some(codes::ROLE_LIMITS_INVALID)),
        ("[worker.model.gemini]\nmodel = \"g\"\n", Some(codes::ROLE_SETTINGS_INVALID)),
        ("[worker]\nmax_concurrent = \"unlimited\"\n", None),
        ("[worker\nmax_concurrent = 2\n", None),
    ];
    for (contents, code) in cases {
        let shop = Workshop::new();
        shop.roles_toml(contents);
        let error = shop.meta_fire("kiln", &[]).expect_err(contents);
        if let Some(code) = code {
            assert_eq!(to_failure(&error).code, code, "{contents:?}");
        }
        shop.assert_nothing_created(contents);
    }
}

// ---- limits: the repository's where it names one, the plugin's otherwise ----

// EP (no file, empty file) + BVA (repository limits 1 and 2, lowering and
// raising the plugin's 3).
// Source: docs/plugins.md ".oat/roles.toml": "`meta fire` settles all of it once — the
// repository's value where it names one, the plugin's otherwise — and records it in the Run
// (`role_limits` and `role_settings` in its output)"; `max_concurrent` "replaces the plugin's
// limit for that role"; src/concurrency.rs `resolve_limits` doc comment: "A role missing from the
// result has no limit"; ADR-0006: a repository "lowers or raises" it.
#[test]
fn the_runs_limits_are_the_repositorys_where_it_names_a_role_and_the_plugins_otherwise() {
    let shop = Workshop::new();
    let fired = shop.meta_fire("no-file", &[]).unwrap();
    assert_eq!(fired["role_limits"], json!({"worker": 3}), "{fired}");
    assert_eq!(fired["role_settings"], json!({}), "{fired}");

    shop.roles_toml("");
    let fired = shop.meta_fire("empty-file", &[]).unwrap();
    assert_eq!(fired["role_limits"], json!({"worker": 3}), "{fired}");
    assert_eq!(fired["role_settings"], json!({}), "{fired}");

    for (row, (contents, expected)) in [
        ("[reviewer]\nmax_concurrent = 1\n", json!({"worker": 3, "reviewer": 1})),
        ("[reviewer]\nmax_concurrent = 2\n", json!({"worker": 3, "reviewer": 2})),
        ("[worker]\nmax_concurrent = 1\n", json!({"worker": 1})),
        ("[worker]\nmax_concurrent = 5\n", json!({"worker": 5})),
        ("[worker]\nbackend = \"codex\"\n", json!({"worker": 3})),
    ]
    .into_iter()
    .enumerate()
    {
        shop.roles_toml(contents);
        let run = format!("run-{row}");
        let fired = shop.meta_fire(&run, &[]).unwrap_or_else(|e| panic!("{contents:?}: {e}"));
        assert_eq!(fired["role_limits"], expected, "{contents:?}");
    }
}

// ---- which backend a launch runs on ----

// Decision table: `role fire --agent` × `[worker] backend`
// × `meta fire --agent`, all eight rows.
// Source: docs/plugins.md ".oat/roles.toml": "A plugin role's backend is, in order: `role fire
// --agent`, this, the Run's. The Run's is `meta fire --agent`, then this under `[oat-meta]`, then
// Claude Code"; ADR-0007 Decision. Expected column computed by hand from that order.
#[test]
fn a_plugin_roles_backend_follows_role_fire_then_the_repository_then_the_run() {
    // (role fire --agent, [worker] backend, meta fire --agent, expected)
    type Row = (Option<&'static str>, Option<&'static str>, Option<&'static str>, &'static str);
    let table: [Row; 8] = [
        (None, None, None, "claude"),
        (None, None, Some("codex"), "codex"),
        (None, Some("codex"), None, "codex"),
        (None, Some("codex"), Some("codex"), "codex"),
        (Some("claude"), None, None, "claude"),
        (Some("claude"), None, Some("codex"), "claude"),
        (Some("claude"), Some("codex"), None, "claude"),
        (Some("claude"), Some("codex"), Some("codex"), "claude"),
    ];
    for (row, (fire_agent, repo_backend, meta_agent, expected)) in table.into_iter().enumerate() {
        let shop = Workshop::new();
        if let Some(backend) = repo_backend {
            shop.roles_toml(&format!("[worker]\nbackend = \"{backend}\"\n"));
        }
        let meta_args: Vec<&str> = meta_agent.map(|a| vec!["--agent", a]).unwrap_or_default();
        shop.meta_fire("kiln", &meta_args).unwrap_or_else(|e| panic!("row {}: {e}", row + 1));
        let fire_args: Vec<&str> = fire_agent.map(|a| vec!["--agent", a]).unwrap_or_default();
        let launched = shop.role_fire("kiln", "worker", "bowl", &fire_args);
        assert_eq!(launched["backend"], expected, "row {}: {launched}", row + 1);
    }
}

// Decision table 5.2: the Run's (oat-meta's) backend.
// Source: docs/plugins.md ".oat/roles.toml": "The Run's is `meta fire --agent`, then this under
// `[oat-meta]`, then Claude Code"; ADR-0007: "`oat-meta`, whose backend is the Run's: `meta fire
// --agent`, the repository's, then Claude Code".
#[test]
fn the_runs_backend_follows_meta_fire_then_the_repository_then_claude_code() {
    let table: [(Option<&str>, Option<&str>, &str); 4] = [
        (None, None, "claude"),
        (None, Some("codex"), "codex"),
        (Some("claude"), Some("codex"), "claude"),
        (Some("codex"), None, "codex"),
    ];
    for (row, (meta_agent, repo_backend, expected)) in table.into_iter().enumerate() {
        let shop = Workshop::new();
        if let Some(backend) = repo_backend {
            shop.roles_toml(&format!("[oat-meta]\nbackend = \"{backend}\"\n"));
        }
        let meta_args: Vec<&str> = meta_agent.map(|a| vec!["--agent", a]).unwrap_or_default();
        let fired = shop.meta_fire("kiln", &meta_args).unwrap_or_else(|e| panic!("row {}: {e}", row + 1));
        assert_eq!(fired["backend"], expected, "row {}: {fired}", row + 1);
    }
}

// Decision table 5.3 rows 6 and 7: `console open --agent` against the
// repository's choice, with and without a plugin choice that agrees with the request.
// Source: docs/plugins.md ".oat/roles.toml": "The console's is this under `[oat-console]`, then its
// plugins' `core/oat-console.toml`; `console open --agent` is used only when neither chooses one
// and is refused when it contradicts them"; ADR-0007 for oat-console.
#[test]
fn a_console_request_that_contradicts_the_repositorys_choice_is_refused() {
    for plugin_choice in [None, Some("claude")] {
        let world = TestWorld::new();
        let repo = tempfile::tempdir().unwrap();
        let mut plugin = PluginBuilder::new(repo.path(), "fixture-plugin", "fixture-plugin")
            .core("oat-meta", "Coordinate.")
            .core("oat-console", "Observe.");
        if let Some(backend) = plugin_choice {
            plugin = plugin.core_toml("oat-console", &format!("backend = \"{backend}\"\n"));
        }
        plugin.finish(&world, repo.path(), "fixture-plugin", "fixture-plugin");
        std::fs::write(repo.path().join(".oat/roles.toml"), "[oat-console]\nbackend = \"codex\"\n").unwrap();

        let opened = oat_agents::console::open(&world.env(), repo.path(), Some(Backend::Claude));
        assert!(opened.is_err(), "plugin choice {plugin_choice:?}: asking for claude contradicts the repository's codex");
    }
}

// ---- which model a launch gets ----

// EP over what the plugin and the repository each set for one backend.
// Source: docs/plugins.md ".oat/roles.toml": "`[<role>.model.<backend>]` — `model` and
// `reasoning_effort` for launches of that role on that backend. Each one set replaces the
// plugin's; one left out keeps the plugin's"; ADR-0007: "a model name belongs to one backend" (a
// setting for codex says nothing about a launch on claude); LaunchSettings::model_for doc comment.
#[test]
fn each_model_field_the_repository_sets_replaces_the_plugins_and_each_it_leaves_out_keeps_it() {
    let setting = |model: Option<&str>, effort: Option<&str>| ModelSetting {
        model: model.map(str::to_string),
        reasoning_effort: effort.map(str::to_string),
    };
    let plugin_both: BTreeMap<Backend, ModelSetting> =
        BTreeMap::from([(Backend::Claude, setting(Some("P"), Some("PE")))]);
    let plugin_none: BTreeMap<Backend, ModelSetting> = BTreeMap::new();
    let repo = |backend: Backend, s: ModelSetting| LaunchSettings { backend: None, model: BTreeMap::from([(backend, s)]) };

    // (plugin, repository, expected for a launch on claude)
    let table = [
        (&plugin_both, LaunchSettings::default(), setting(Some("P"), Some("PE"))),
        (&plugin_both, repo(Backend::Claude, setting(Some("R"), None)), setting(Some("R"), Some("PE"))),
        (&plugin_both, repo(Backend::Claude, setting(None, Some("RE"))), setting(Some("P"), Some("RE"))),
        (&plugin_both, repo(Backend::Claude, setting(Some("R"), Some("RE"))), setting(Some("R"), Some("RE"))),
        (&plugin_both, repo(Backend::Codex, setting(Some("R"), Some("RE"))), setting(Some("P"), Some("PE"))),
        (&plugin_none, repo(Backend::Claude, setting(Some("R"), None)), setting(Some("R"), None)),
        (&plugin_none, LaunchSettings::default(), setting(None, None)),
    ];
    for (row, (plugin, repository, expected)) in table.into_iter().enumerate() {
        assert_eq!(repository.model_for(Backend::Claude, plugin), expected, "row {}", row + 1);
    }
}

// The same rule end to end: the repository sets only the model for claude.
// Source: as above; the Dispatch record keeps "the model and reasoning effort it was launched
// with" (DispatchRecord doc comment).
#[test]
fn a_launch_takes_the_repositorys_model_and_keeps_the_plugins_effort() {
    let shop = Workshop::new();
    shop.roles_toml("[worker.model.claude]\nmodel = \"repo-claude\"\n");
    shop.meta_fire("kiln", &["--agent", "claude"]).unwrap();
    let launched = shop.role_fire("kiln", "worker", "bowl", &[]);
    assert_eq!(shop.launched_model(&launched), (some("repo-claude"), some("plugin-effort")));
}

// ---- a Run keeps the settings it started with ----

// State transition: change roles.toml after `meta fire`.
// Source: docs/plugins.md ".oat/roles.toml": "`meta fire` settles all of it once … so a change to
// either file affects the next Run, never one already running"; ADR-0006 and ADR-0007
// Consequences: "Changing `.oat/roles.toml` … affects the next Run …, never a Run already running".
#[test]
fn changing_roles_toml_affects_the_next_run_and_never_the_running_one() {
    let shop = Workshop::new();
    shop.roles_toml("[worker]\nmax_concurrent = 2\nbackend = \"codex\"\n");
    shop.meta_fire("first", &["--agent", "claude"]).unwrap();

    shop.roles_toml("[worker]\nmax_concurrent = 1\nbackend = \"claude\"\n");
    let launched = shop.role_fire("first", "worker", "bowl", &[]);
    assert_eq!(launched["backend"], "codex", "the running Run keeps its settings: {launched}");
    let store = oat_agents::store::Store::open(&shop.world.env()).unwrap();
    assert_eq!(store.load_run("first").unwrap().role_limits.get("worker"), Some(&2));

    let fired = shop.meta_fire("second", &["--agent", "codex"]).unwrap();
    assert_eq!(fired["role_limits"], json!({"worker": 1}));
    let launched = shop.role_fire("second", "worker", "vase", &[]);
    assert_eq!(launched["backend"], "claude", "the next Run takes the new settings: {launched}");
}

// State transition: change the plugin's own default after `meta fire`.
// Source: docs/plugins.md ".oat/roles.toml": "a change to either file affects the next Run, never
// one already running" — "either file" is the plugin's role.toml or .oat/roles.toml.
#[test]
fn changing_the_plugins_default_after_meta_fire_never_reaches_the_running_run() {
    let shop = Workshop::new();
    shop.meta_fire("first", &["--agent", "claude"]).unwrap();
    std::fs::write(
        shop.path().join("fixture-plugin/roles/worker/role.toml"),
        "description = \"role\"\nstart = \"fresh\"\n[model.claude]\nmodel = \"changed-model\"\n",
    )
    .unwrap();
    let launched = shop.role_fire("first", "worker", "bowl", &[]);
    assert_eq!(shop.launched_model(&launched), (some("plugin-claude"), some("plugin-effort")));
}

// State transition: roles.toml becomes invalid while a Run is running.
// Source: as above — the Run's settings were settled at `meta fire`, so the running Run does not
// read the file again.
#[test]
fn an_invalid_roles_toml_written_after_meta_fire_does_not_stop_the_running_run() {
    let shop = Workshop::new();
    shop.meta_fire("first", &["--agent", "claude"]).unwrap();
    shop.roles_toml("[ghost]\nmax_concurrent = 0\n");
    let launched = shop.role_fire("first", "worker", "bowl", &[]);
    assert_eq!(launched["role"], "worker");
}
