// SPDX-License-Identifier: MIT
// Copyright (c) 2026 oat-agents contributors

//! Several plugins combined into one catalog with `plugin::load_catalog` (docs/plugins.md
//! "core/" and "Validation", ADR-0002). Every expected value is named above its test as
//! `Source:`; none is copied from what the loader prints today.

use oat_agents::plugin::{load_catalog, PluginError};
use oat_agents::role::{Backend, CoreRole, RoleCatalog};
use std::path::{Path, PathBuf};

const META: &str = "core/oat-meta-instruction.md";
const CONSOLE: &str = "core/oat-console-instruction.md";

/// Plugin directories under one temporary root, each written file by file.
struct Plugins {
    root: tempfile::TempDir,
}

impl Plugins {
    fn new() -> Self {
        Self { root: tempfile::tempdir().unwrap() }
    }

    /// Creates plugin `name` (its directory is named the same) with only a manifest.
    fn plugin(&self, name: &str) -> PathBuf {
        let dir = self.root.path().join(name);
        self.write(&dir, "oat-plugin.toml", &format!("format_version = 1\nname = \"{name}\"\ndescription = \"d\"\n"));
        dir
    }

    fn write(&self, dir: &Path, relative: &str, contents: &str) {
        let path = dir.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }

    fn role(&self, dir: &Path, role: &str) {
        self.write(dir, &format!("roles/{role}/role.toml"), "description = \"r\"\nstart = \"fresh\"\n");
        self.write(dir, &format!("roles/{role}/instructions.md"), "Work.");
    }

    fn skill(&self, dir: &Path, skill: &str) {
        self.write(dir, &format!("skills/{skill}/SKILL.md"), "# Skill");
    }

    /// A plugin that supplies both core roles' instructions and nothing else.
    fn core_plugin(&self, name: &str, meta: &str, console: &str) -> PathBuf {
        let dir = self.plugin(name);
        self.write(&dir, META, meta);
        self.write(&dir, CONSOLE, console);
        dir
    }
}

fn refused(dirs: &[PathBuf]) -> String {
    match load_catalog(dirs) {
        Ok(_) => panic!("expected the plugin set to be refused"),
        Err(errors) => text(&errors),
    }
}

fn text(errors: &[PluginError]) -> String {
    errors.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("; ")
}

fn meta_instructions(dirs: &[PathBuf]) -> String {
    let (catalog, _) = load_catalog(dirs).unwrap_or_else(|errors| panic!("expected to load: {}", text(&errors)));
    catalog.core_role(CoreRole::Meta).unwrap().instructions.clone()
}

// ---- which plugin supplies the core roles' instructions ----

// BVA: no plugin at all.
// Source: docs/plugins.md "core/": "at least one must supply `core/oat-meta-instruction.md`, and
// at least one must supply `core/oat-console-instruction.md` — loading the whole set fails,
// naming the missing file, if none does".
#[test]
fn an_empty_plugin_set_fails_naming_both_core_instruction_files() {
    let all = refused(&[]);
    assert!(all.contains(META), "{all}");
    assert!(all.contains(CONSOLE), "{all}");
}

// Decision table rows 2 and 3: one core role supplied.
// Source: docs/plugins.md "core/": the set fails "naming the missing file" — the one supplied is
// not missing, so it is not named.
#[test]
fn a_plugin_set_missing_one_core_instruction_file_names_only_that_file() {
    let p = Plugins::new();
    let meta_only = p.plugin("meta-only");
    p.write(&meta_only, META, "Coordinate.");
    let all = refused(&[meta_only]);
    assert!(all.contains(CONSOLE), "{all}");
    assert!(!all.contains(META), "the supplied file is not reported missing: {all}");

    let console_only = p.plugin("console-only");
    p.write(&console_only, CONSOLE, "Observe.");
    let all = refused(&[console_only]);
    assert!(all.contains(META), "{all}");
    assert!(!all.contains(CONSOLE), "{all}");
}

// Decision table row 4: each core file from a different plugin; the other
// plugin-count bounds (0 plugins is above): 1, 2 and 3 plugins all load and their
// roles are combined.
// Source: docs/plugins.md "core/": "A single plugin need not supply either"; a plugin that "only
// adds roles" works with another that supplies the core files (ADR-0002 Consequences).
#[test]
fn the_core_instruction_files_may_come_from_different_plugins() {
    let p = Plugins::new();
    let a = p.plugin("a");
    p.write(&a, META, "Coordinate.");
    p.role(&a, "planner");
    let b = p.plugin("b");
    p.write(&b, CONSOLE, "Observe.");
    p.role(&b, "worker");
    let c = p.plugin("c");
    p.role(&c, "reviewer");

    let one = p.core_plugin("one", "Coordinate.", "Observe.");
    assert!(load_catalog(&[one]).is_ok());

    let (two, refs) = load_catalog(&[a.clone(), b.clone()]).unwrap_or_else(|e| panic!("{}", text(&e)));
    assert_eq!(refs.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), vec!["a", "b"]);
    let mut roles = two.role_names();
    roles.sort();
    assert_eq!(roles, vec!["planner", "worker"]);

    let (three, _) = load_catalog(&[a, b, c]).unwrap_or_else(|e| panic!("{}", text(&e)));
    let mut roles = three.role_names();
    roles.sort();
    assert_eq!(roles, vec!["planner", "reviewer", "worker"]);
}

// ---- joining instructions in plugin order ----

// BVA (2 and 3 contributors) and the order swapped.
// Source: docs/plugins.md "core/": "When several plugins supply the same core role's
// instructions, they are joined with a blank line between them, in the order the plugins are
// listed"; ADR-0002: "joined in the order the plugins are listed". A blank line between two
// texts without trailing newlines is "\n\n" (hand computed).
#[test]
fn core_instructions_are_joined_with_a_blank_line_in_the_order_the_plugins_are_listed() {
    let p = Plugins::new();
    let alpha = p.core_plugin("alpha", "Alpha", "Observe.");
    let beta = p.plugin("beta");
    p.write(&beta, META, "Beta");
    let gamma = p.plugin("gamma");
    p.write(&gamma, META, "Gamma");

    assert_eq!(meta_instructions(&[alpha.clone(), beta.clone()]), "Alpha\n\nBeta");
    assert_eq!(meta_instructions(&[beta.clone(), alpha.clone()]), "Beta\n\nAlpha");
    assert_eq!(meta_instructions(&[gamma, alpha, beta]), "Gamma\n\nAlpha\n\nBeta");
}

// ---- conflicts between plugins ----

// EP: the three core-role settings two plugins can both supply.
// Source: docs/plugins.md "core/": "A skill or a per-backend model declared for a core role by
// more than one plugin is a conflict, reported by name, not resolved by picking one silently";
// "Two plugins choosing the console's backend is a conflict like any other"; "Validation": each is
// "reported by the plugin names involved".
#[test]
fn two_plugins_supplying_the_same_core_role_setting_conflict_naming_both() {
    let cases = [
        ("core/oat-meta.toml", "skills = [\"notes\"]\n", "notes"),
        ("core/oat-meta.toml", "[model.claude]\nmodel = \"m\"\n", "model"),
        ("core/oat-console.toml", "backend = \"codex\"\n", "backend"),
    ];
    for (file, contents, topic) in cases {
        let p = Plugins::new();
        let first = p.core_plugin("first-team", "Coordinate.", "Observe.");
        let second = p.core_plugin("second-team", "Also coordinate.", "Also observe.");
        for dir in [&first, &second] {
            p.skill(dir, "notes");
            p.write(dir, file, contents);
        }
        let all = refused(&[first, second]);
        assert!(all.contains("first-team") && all.contains("second-team"), "{file} {contents:?}: {all}");
        assert!(all.contains(topic), "the conflict names what collided: {all}");
    }
}

// BVA: the same core role's model, but for different backends.
// Source: docs/plugins.md "core/": the conflict is "a per-backend model declared … by more than one
// plugin" — a model for claude and a model for codex are two different per-backend models.
#[test]
fn models_for_different_backends_from_two_plugins_do_not_conflict() {
    let p = Plugins::new();
    let first = p.core_plugin("first-team", "Coordinate.", "Observe.");
    p.write(&first, "core/oat-meta.toml", "[model.claude]\nmodel = \"claude-model\"\n");
    let second = p.plugin("second-team");
    p.write(&second, META, "Also coordinate.");
    p.write(&second, "core/oat-meta.toml", "[model.codex]\nmodel = \"codex-model\"\n");

    let (catalog, _) = load_catalog(&[first, second]).unwrap_or_else(|e| panic!("{}", text(&e)));
    let models = &catalog.core_role(CoreRole::Meta).unwrap().models;
    assert_eq!(models[&Backend::Claude].model.as_deref(), Some("claude-model"));
    assert_eq!(models[&Backend::Codex].model.as_deref(), Some("codex-model"));
}

// ---- collecting every combination error ----

// Error collection across plugins: a role conflict and a core skill conflict
// at once.
// Source: docs/plugins.md "Validation": "Combining several plugins into one Run works the same way
// — a role name two plugins both define, and a core role's skill or model two plugins both supply,
// are each reported".
#[test]
fn a_role_conflict_and_a_core_skill_conflict_are_reported_together() {
    let p = Plugins::new();
    let first = p.core_plugin("first-team", "Coordinate.", "Observe.");
    let second = p.core_plugin("second-team", "Also coordinate.", "Also observe.");
    for dir in [&first, &second] {
        p.role(dir, "worker");
        p.skill(dir, "notes");
        p.write(dir, "core/oat-console.toml", "skills = [\"notes\"]\n");
    }
    let all = refused(&[first, second]);
    assert!(all.contains("'worker'"), "the role conflict: {all}");
    assert!(all.contains("'notes'"), "the skill conflict: {all}");
}

// Error collection: one plugin fails to load, two others conflict.
// Source: src/plugin/mod.rs doc comment on the Loader: "Loading every plugin before combining
// means a directory that fails to load and a role-name conflict elsewhere are both reported in
// one run".
#[test]
#[ignore = "bug: when one plugin fails to load, a role-name conflict between the others is not reported (#19)"]
fn a_plugin_that_fails_to_load_and_a_role_conflict_elsewhere_are_both_reported() {
    let p = Plugins::new();
    let broken = p.core_plugin("broken-team", "Coordinate.", "Observe.");
    p.write(&broken, "oat-plugin.toml", "format_version = 1\nname = \"broken-team\"\n");
    let first = p.plugin("first-team");
    p.role(&first, "worker");
    let second = p.plugin("second-team");
    p.role(&second, "worker");

    let all = refused(&[broken, first, second]);
    assert!(all.contains("oat-plugin.toml"), "the broken manifest: {all}");
    assert!(all.contains("'worker'") && all.contains("first-team") && all.contains("second-team"), "the conflict: {all}");
}
