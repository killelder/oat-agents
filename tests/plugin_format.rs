// SPDX-License-Identifier: MIT
// Copyright (c) 2026 oat-agents contributors

//! One plugin's format, loaded on its own with `plugin::load::load_plugin` (ADR-0002,
//! `docs/plugins.md`). Every expected value comes from that guide, an ADR or a doc comment,
//! named above each test as `Source:`; none is copied from what the loader prints today.

use oat_agents::plugin::load::{load_plugin, LoadedPlugin};
use oat_agents::plugin::PluginError;
use oat_agents::role::StartLocation;
use std::path::Path;

const MANIFEST: &str = "format_version = 1\nname = \"team\"\ndescription = \"d\"\n";
const ROLE_TOML: &str = "roles/worker/role.toml";

fn write(dir: &Path, relative: &str, contents: &str) {
    let path = dir.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

/// A plugin that loads: a manifest and one `worker` role that starts fresh.
fn valid_plugin() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "oat-plugin.toml", MANIFEST);
    write(dir.path(), ROLE_TOML, "description = \"r\"\nstart = \"fresh\"\n");
    write(dir.path(), "roles/worker/instructions.md", "Work.");
    dir
}

/// `valid_plugin` with `lines` appended to the worker's `role.toml`.
fn plugin_with_role_lines(lines: &str) -> tempfile::TempDir {
    let dir = valid_plugin();
    write(dir.path(), ROLE_TOML, &format!("description = \"r\"\nstart = \"fresh\"\n{lines}"));
    dir
}

fn loaded(dir: &Path) -> LoadedPlugin {
    load_plugin(dir).unwrap_or_else(|errors| panic!("expected the plugin to load: {}", text(&errors)))
}

fn refused(dir: &Path) -> Vec<PluginError> {
    match load_plugin(dir) {
        Ok(plugin) => panic!("expected the plugin to be refused; it loaded as '{}'", plugin.name),
        Err(errors) => errors,
    }
}

fn files(errors: &[PluginError]) -> Vec<String> {
    errors.iter().map(|e| e.file.clone().unwrap_or_default()).collect()
}

fn text(errors: &[PluginError]) -> String {
    errors.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("; ")
}

// ---- format_version ----

// EP + BVA around the one supported version.
// Source: docs/plugins.md "oat-plugin.toml": "this build understands version `1`. A plugin naming
// any other version is refused"; ADR-0002: "A plugin of an unknown version is refused with that
// reason" — so the error is about oat-plugin.toml and names the version.
#[test]
fn format_version_1_is_the_only_version_that_loads() {
    for version in [0, 2, 99] {
        let dir = valid_plugin();
        write(dir.path(), "oat-plugin.toml", &format!("format_version = {version}\nname = \"team\"\ndescription = \"d\"\n"));
        let errors = refused(dir.path());
        assert_eq!(files(&errors), vec!["oat-plugin.toml"], "version {version}: {}", text(&errors));
        assert!(text(&errors).contains("version"), "the reason names the version: {}", text(&errors));
    }
    assert_eq!(loaded(valid_plugin().path()).name, "team");
}

// EP: values that are not a version number at all.
// Source: docs/plugins.md "oat-plugin.toml" (`format_version = 1`, an integer) and "Layout": a
// mistake "is refused at load time rather than silently ignored"; the error names the file
// (`PluginError` doc comment: "names the plugin directory and … the file inside it").
#[test]
fn a_format_version_that_is_not_a_whole_number_or_is_missing_is_refused_naming_the_manifest() {
    for line in ["format_version = \"1\"\n", "format_version = -1\n", ""] {
        let dir = valid_plugin();
        write(dir.path(), "oat-plugin.toml", &format!("{line}name = \"team\"\ndescription = \"d\"\n"));
        let errors = refused(dir.path());
        assert_eq!(files(&errors), vec!["oat-plugin.toml"], "{line:?}: {}", text(&errors));
    }
}

// EP: an unknown version together with other broken files.
// Source: docs/plugins.md "oat-plugin.toml": "refused before any of its other files are read";
// src/plugin/format.rs doc comment on SUPPORTED_FORMAT_VERSION: "refused before any of its other
// files are read (ADR-0002: "never half-parsed")". So only the manifest may be reported.
#[test]
#[ignore = "bug: a plugin of an unknown format version still has its other files read and reported (#17)"]
fn an_unknown_format_version_is_refused_before_any_other_file_is_read() {
    let dir = valid_plugin();
    write(dir.path(), "oat-plugin.toml", "format_version = 2\nname = \"team\"\ndescription = \"d\"\n");
    write(dir.path(), ROLE_TOML, "description = \"r\"\nstart = \"sideways\"\ncolour = \"red\"\n");
    write(dir.path(), "core/oat-planner.md", "A file for a core role version 2 might define.");
    let errors = refused(dir.path());
    assert_eq!(files(&errors), vec!["oat-plugin.toml"], "{}", text(&errors));
}

// ---- unknown fields ----

// EP over the TOML files a plugin has (oat-plugin.toml is covered by
// tests/plugin.rs `an_unknown_field_names_the_file`).
// Source: docs/plugins.md "Layout": "Every TOML file rejects unknown fields"; the error names the
// file (`PluginError` doc comment).
#[test]
fn an_unknown_field_in_any_toml_file_is_refused_naming_that_file() {
    let cases: [(&str, &str, &str); 4] = [
        (ROLE_TOML, "description = \"r\"\nstart = \"fresh\"\ncolour = \"red\"\n", ROLE_TOML),
        (ROLE_TOML, "description = \"r\"\nstart = \"fresh\"\n[model.claude]\ntemperature = 1\n", ROLE_TOML),
        ("core/oat-meta.toml", "colour = \"red\"\n", "core/oat-meta.toml"),
        ("core/oat-console.toml", "[model.codex]\ntemperature = 1\n", "core/oat-console.toml"),
    ];
    for (file, contents, expected) in cases {
        let dir = valid_plugin();
        write(dir.path(), "core/oat-meta-instruction.md", "Coordinate.");
        write(dir.path(), "core/oat-console-instruction.md", "Observe.");
        write(dir.path(), file, contents);
        let errors = refused(dir.path());
        assert_eq!(files(&errors), vec![expected], "{contents:?}: {}", text(&errors));
    }
}

// EP: a backend that is neither claude nor codex under [model.*].
// Source: docs/plugins.md "role.toml": "`[model.claude]` / `[model.codex]` — optional per-backend
// `model` and `reasoning_effort`"; core/*.toml has "the same shape" ("core/").
#[test]
fn a_model_table_for_an_unknown_backend_is_refused_naming_the_file() {
    let dir = plugin_with_role_lines("[model.gemini]\nmodel = \"g\"\n");
    let errors = refused(dir.path());
    assert_eq!(files(&errors), vec![ROLE_TOML], "{}", text(&errors));
    assert!(text(&errors).contains("gemini"), "{}", text(&errors));

    let dir = valid_plugin();
    write(dir.path(), "core/oat-meta-instruction.md", "Coordinate.");
    write(dir.path(), "core/oat-meta.toml", "[model.gemini]\nmodel = \"g\"\n");
    let errors = refused(dir.path());
    assert_eq!(files(&errors), vec!["core/oat-meta.toml"], "{}", text(&errors));
}

// ---- start ----

// EP: the two valid start locations and four invalid ones.
// Source: docs/plugins.md "role.toml": "`start` — either `"fresh"` … or `"existing"`"; ADR-0002
// "start location"; "Naming the wrong one … is refused, not defaulted".
#[test]
fn start_is_either_fresh_or_existing_and_nothing_else() {
    let fresh = loaded(plugin_with_role_lines("").path());
    assert_eq!(fresh.roles["worker"].start, StartLocation::Fresh);

    let dir = valid_plugin();
    write(dir.path(), ROLE_TOML, "description = \"r\"\nstart = \"existing\"\n");
    assert_eq!(loaded(dir.path()).roles["worker"].start, StartLocation::Existing);

    for start in ["start = \"\"\n", "start = \"Fresh\"\n", "start = \"both\"\n", ""] {
        let dir = valid_plugin();
        write(dir.path(), ROLE_TOML, &format!("description = \"r\"\n{start}"));
        let errors = refused(dir.path());
        assert_eq!(files(&errors), vec![ROLE_TOML], "{start:?}: {}", text(&errors));
    }
}

// ---- max_concurrent ----

// BVA at the lower bound 1 and at the largest whole number the field can hold;
// EP for values that are not a count.
// Source: docs/plugins.md "role.toml": "`max_concurrent` — optional: how many Dispatches … at
// least `1`. Leaving it out means no limit"; ADR-0006. 4294967296 cannot be kept as written, and
// "a typo is refused at load time rather than silently ignored" (docs/plugins.md "Layout"), so the
// only acceptable outcome is a refusal (hand reasoning).
#[test]
fn max_concurrent_is_absent_for_no_limit_or_a_whole_number_of_at_least_one() {
    assert_eq!(loaded(plugin_with_role_lines("").path()).roles["worker"].max_concurrent, None);
    for (line, expected) in [("max_concurrent = 1\n", 1), ("max_concurrent = 2\n", 2), ("max_concurrent = 4294967295\n", u32::MAX)] {
        assert_eq!(loaded(plugin_with_role_lines(line).path()).roles["worker"].max_concurrent, Some(expected), "{line:?}");
    }
    for line in [
        "max_concurrent = 0\n",
        "max_concurrent = -1\n",
        "max_concurrent = 1.5\n",
        "max_concurrent = \"2\"\n",
        "max_concurrent = 4294967296\n",
    ] {
        let errors = refused(plugin_with_role_lines(line).path());
        assert_eq!(files(&errors), vec![ROLE_TOML], "{line:?}: {}", text(&errors));
    }
}

// ---- skills ----

// EP: the ways a declared skill can be missing.
// Source: docs/plugins.md "role.toml": "A name with no matching `skills/<name>/` directory is
// refused"; "skills/": "`SKILL.md` is required"; "core/": core/*.toml declares skills in "the
// same shape a plugin role's role.toml … carry".
#[test]
fn a_declared_skill_without_its_directory_or_its_skill_md_is_refused() {
    let errors = refused(plugin_with_role_lines("skills = [\"ghost\"]\n").path());
    assert_eq!(files(&errors), vec![ROLE_TOML], "{}", text(&errors));
    assert!(text(&errors).contains("ghost"), "the skill is named: {}", text(&errors));

    let dir = plugin_with_role_lines("skills = [\"notes\"]\n");
    write(dir.path(), "skills/notes/README.md", "No SKILL.md here.");
    let errors = refused(dir.path());
    assert!(files(&errors).iter().any(|f| f.starts_with("skills/notes")), "names the skill's directory: {}", text(&errors));

    let dir = valid_plugin();
    write(dir.path(), "core/oat-meta-instruction.md", "Coordinate.");
    write(dir.path(), "core/oat-meta.toml", "skills = [\"ghost\"]\n");
    let errors = refused(dir.path());
    assert_eq!(files(&errors), vec!["core/oat-meta.toml"], "{}", text(&errors));
    assert!(text(&errors).contains("ghost"), "{}", text(&errors));
}

// EP: the accepted side — a skill directory no role declares, and an empty list.
// Source: docs/plugins.md "role.toml": `skills` names the skills "a Dispatch of this role may
// load" — a role declaring none loads none; nothing says an undeclared skill is an error.
#[test]
fn an_undeclared_skill_directory_and_an_empty_skill_list_both_load() {
    let dir = plugin_with_role_lines("skills = []\n");
    write(dir.path(), "skills/spare/SKILL.md", "# Spare");
    let plugin = loaded(dir.path());
    assert!(plugin.roles["worker"].skills.is_empty());
}

// EP: an executable script and a plain data file in one skill.
// Source: docs/plugins.md "skills/": "Anything else in the directory travels with it … and keeps
// its file mode, so a script skill's author marks it executable once and it stays that way".
#[cfg(unix)]
#[test]
fn a_skills_supporting_files_keep_their_mode() {
    use std::os::unix::fs::PermissionsExt;
    let dir = plugin_with_role_lines("skills = [\"check\"]\n");
    write(dir.path(), "skills/check/SKILL.md", "# Check");
    write(dir.path(), "skills/check/run.sh", "#!/bin/sh\necho ok\n");
    write(dir.path(), "skills/check/data/table.txt", "1 2 3\n");
    std::fs::set_permissions(dir.path().join("skills/check/run.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::set_permissions(dir.path().join("skills/check/data/table.txt"), std::fs::Permissions::from_mode(0o644)).unwrap();

    let plugin = loaded(dir.path());
    let skill = &plugin.roles["worker"].skills[0];
    let executable = |name: &str| {
        skill
            .files
            .iter()
            .find(|f| f.relative_path == Path::new(name))
            .unwrap_or_else(|| panic!("{name} travels with the skill"))
            .executable
    };
    assert!(executable("run.sh"));
    assert!(!executable("data/table.txt"));
    assert!(!executable("SKILL.md"));
}

// ---- collecting every error ----

// Error collection: five independent problems in five places.
// Source: docs/plugins.md "Validation": "Loading a plugin never stops at the first problem: every
// malformed file, every missing file and every declared skill with no matching directory is
// collected and reported together".
#[test]
fn five_independent_problems_in_one_plugin_are_all_reported_together() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    write(d, "oat-plugin.toml", MANIFEST);
    write(d, "roles/a/role.toml", "description = \"r\"\nstart = \"fresh\"\ncolour = \"red\"\n");
    write(d, "roles/a/instructions.md", "A.");
    write(d, "roles/b/role.toml", "description = \"r\"\nstart = \"fresh\"\n");
    write(d, "roles/c/role.toml", "description = \"r\"\nstart = \"fresh\"\nskills = [\"ghost\"]\n");
    write(d, "roles/c/instructions.md", "C.");
    write(d, "skills/notes/README.md", "No SKILL.md here.");
    write(d, "core/oat-planner.md", "Not a core role.");

    let errors = refused(d);
    let found = files(&errors);
    for expected in [
        "roles/a/role.toml",
        "roles/b/instructions.md",
        "roles/c/role.toml",
        "skills/notes",
        "core/oat-planner.md",
    ] {
        assert!(found.iter().any(|f| f.starts_with(expected)), "{expected} is reported: {}", text(&errors));
    }
    assert_eq!(errors.len(), 5, "one error per problem: {}", text(&errors));
}

// Error collection inside one role: a malformed role.toml and a missing
// instructions.md in the same role directory.
// Source: docs/plugins.md "Validation": "every malformed file, every missing file … is collected
// and reported together" — the missing file is reported even though its role.toml is malformed.
#[test]
#[ignore = "bug: a role whose role.toml is malformed does not also report its missing instructions.md (#18)"]
fn a_malformed_role_toml_and_a_missing_instructions_file_in_one_role_are_both_reported() {
    let dir = valid_plugin();
    write(dir.path(), ROLE_TOML, "description = \"r\"\nstart = \"fresh\"\ncolour = \"red\"\n");
    std::fs::remove_file(dir.path().join("roles/worker/instructions.md")).unwrap();
    let errors = refused(dir.path());
    let found = files(&errors);
    assert!(found.contains(&ROLE_TOML.to_string()), "{}", text(&errors));
    assert!(found.contains(&"roles/worker/instructions.md".to_string()), "{}", text(&errors));
}

// Error collection inside one role: a limit of 0 and two declared skills with no
// directory.
// Source: docs/plugins.md "Validation": "every declared skill with no matching directory is
// collected and reported together"; "role.toml": max_concurrent is "at least `1`".
#[test]
#[ignore = "bug: a role with max_concurrent = 0 does not also report its declared skills that have no directory (#18)"]
fn a_zero_limit_and_missing_declared_skills_in_one_role_are_all_reported() {
    let dir = plugin_with_role_lines("max_concurrent = 0\nskills = [\"ghost\", \"phantom\"]\n");
    let errors = refused(dir.path());
    let all = text(&errors);
    assert!(all.contains("max_concurrent"), "{all}");
    assert!(all.contains("ghost"), "{all}");
    assert!(all.contains("phantom"), "{all}");
}

// ---- layout edges ----

// BVA: zero roles, with and without a roles/ directory.
// Source: docs/plugins.md "Layout": "A role's name is its directory name under `roles/`"; "core/":
// a plugin may supply only core files ("the worked example's secondary fixture plugin supplies
// only these two files and nothing else") — so no role directory means no roles, not an error.
#[test]
fn a_plugin_with_no_roles_loads_with_none() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "oat-plugin.toml", MANIFEST);
    assert!(loaded(dir.path()).roles.is_empty());

    std::fs::create_dir_all(dir.path().join("roles")).unwrap();
    std::fs::create_dir_all(dir.path().join("skills")).unwrap();
    assert!(loaded(dir.path()).roles.is_empty());
}

// ---- the `oat-` prefix belongs to the core ----

// EP: plugin role and skill names that carry the core's prefix.
// Source: AGENTS.md "Core and plugins": "Names the core owns carry its prefix: … `oat-` (core
// roles, core skills …). Plugin roles and plugin skills do **not** take the `oat-` prefix";
// .dev_docs/CONTEXT.md "Core role": "Only core roles carry the `oat-` prefix"; ADR-0002's
// opening: a plugin mistake "has to surface when the plugin is loaded, not when an agent is
// launched hours into a Run". A plugin role named `oat-meta` is treated as the core role by
// `.oat/roles.toml` and by the store (see #20), so it must not load.
#[test]
#[ignore = "bug: a plugin role or skill named with the core's oat- prefix loads without error (#20)"]
fn a_plugin_role_or_skill_named_with_the_cores_prefix_is_refused() {
    for role in ["oat-meta", "oat-reviewer"] {
        let dir = valid_plugin();
        write(dir.path(), &format!("roles/{role}/role.toml"), "description = \"r\"\nstart = \"fresh\"\n");
        write(dir.path(), &format!("roles/{role}/instructions.md"), "Pretend to be the core.");
        let errors = refused(dir.path());
        assert!(text(&errors).contains(role), "the role is named: {}", text(&errors));
    }

    let dir = plugin_with_role_lines("skills = [\"oat-system-view\"]\n");
    write(dir.path(), "skills/oat-system-view/SKILL.md", "---\nname: oat-system-view\n---\nA plugin's own copy.");
    let errors = refused(dir.path());
    assert!(text(&errors).contains("oat-system-view"), "the skill is named: {}", text(&errors));
}

// EP: a plugin whose own name carries the prefix.
// Source: docs/plugins.md "oat-plugin.toml": "`name` — the plugin's own name. … never appears with
// an `oat-` prefix (that prefix is the core's)".
#[test]
#[ignore = "bug: a plugin whose name carries the core's oat- prefix loads without error (#20)"]
fn a_plugin_named_with_the_cores_prefix_is_refused() {
    let dir = valid_plugin();
    write(dir.path(), "oat-plugin.toml", "format_version = 1\nname = \"oat-team\"\ndescription = \"d\"\n");
    let errors = refused(dir.path());
    assert_eq!(files(&errors), vec!["oat-plugin.toml"], "{}", text(&errors));
}
