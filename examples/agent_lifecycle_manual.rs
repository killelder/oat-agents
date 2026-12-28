// SPDX-License-Identifier: MIT
// Copyright (c) 2026 oat-agents contributors

//! Prepares an isolated Run; the tester performs and judges all subsequent CLI operations.
#[path = "../tests/common/mod.rs"]
mod common;

use anyhow::{Context, Result, ensure};
use clap::Parser;
use common::{PluginBuilder, TestWorld};
use oat_agents::role::memory::InMemoryCatalogBuilder;
use oat_agents::{Cli, execute};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

fn git(repo: &Path, args: &[&str]) -> Result<()> {
    let output = Command::new("git").current_dir(repo).args(args).output()?;
    ensure!(
        output.status.success(),
        "fixture git failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

fn main() -> Result<()> {
    let case = std::env::args()
        .nth(1)
        .context("usage: cargo run --example agent_lifecycle_manual -- 1|2|3|4")?;
    ensure!(
        ["1", "2", "3", "4"].contains(&case.as_str()),
        "case must be 1, 2, 3 or 4"
    );
    let scratch = tempfile::Builder::new()
        .prefix("oat-lifecycle-manual-")
        .tempdir()?;
    let home = scratch.path().join("fixture-home");
    fs::create_dir(&home)?;
    let tmux_log = scratch.path().join("tmux.log");
    let world = TestWorld {
        scratch,
        home,
        tmux_log,
    };
    let root = world.scratch.path().to_path_buf();
    let repo = root.join("repo");
    fs::create_dir(&repo)?;
    git(&repo, &["init", "-q", "-b", "main"])?;
    git(&repo, &["config", "user.name", "Lifecycle Tester"])?;
    git(&repo, &["config", "user.email", "test@example.com"])?;
    fs::write(
        repo.join("README.md"),
        "Temporary lifecycle manual-test repository.\n",
    )?;
    git(&repo, &["add", "README.md"])?;
    git(&repo, &["commit", "-q", "-m", "initial manual fixture"])?;
    PluginBuilder::new(&repo, "fixture-plugin", "fixture-plugin")
        .role("unlimited", "existing", "Inspect the repository.")
        .role("limited", "existing", "Inspect the repository.")
        .max_concurrent("limited", 1)
        .role("fresh", "fresh", "Work in a new worktree.")
        .with_default_core()
        .finish(&world, &repo, "fixture-plugin", "fixture-plugin");
    let log = root.join("log");
    let env = world
        .env()
        .with_var("OAT_AGENTS_LOG_DIR", log.to_string_lossy().into_owned());
    let repo_text = repo.to_string_lossy();
    let cli = Cli::try_parse_from([
        "oat-agents",
        "meta",
        "fire",
        "--repo",
        repo_text.as_ref(),
        "--name",
        "manual",
        "--prompt",
        "manual lifecycle checks",
        "--agent",
        "claude",
    ])?;
    let meta = execute(cli, &env, &InMemoryCatalogBuilder::new().build())?;
    fs::write(root.join("meta.json"), serde_json::to_string_pretty(&meta)?)?;
    fs::write(root.join("case.txt"), &case)?;
    let failing_tmux = root.join("fail-new-session.sh");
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
    )?;
    fs::set_permissions(&failing_tmux, fs::Permissions::from_mode(0o755))?;
    let mut shell = String::from("# Generated local fixture environment.\n");
    let bindings = [
        (
            "OAT_AGENTS_STATE_DIR",
            root.join("state").to_string_lossy().into_owned(),
        ),
        ("OAT_AGENTS_LOG_DIR", log.to_string_lossy().into_owned()),
        (
            "OAT_TMUX_COMMAND",
            root.join("fake-tmux.sh").to_string_lossy().into_owned(),
        ),
        ("OAT_TMUX_SOCKET", "oat-lifecycle-manual".to_string()),
        ("OAT_RUN_ID", "manual".to_string()),
        ("OAT_LIFECYCLE_LAB", root.to_string_lossy().into_owned()),
        ("OAT_LIFECYCLE_REPO", repo.to_string_lossy().into_owned()),
        (
            "OAT_LIFECYCLE_MANIFEST",
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("Cargo.toml")
                .to_string_lossy()
                .into_owned(),
        ),
    ];
    for (key, value) in bindings {
        shell.push_str(&format!("export {key}={}\n", quoted(&value)));
    }
    shell.push_str("unset OAT_DISPATCH_ID\noatlab() {\n  cargo run --quiet --locked --manifest-path \"$OAT_LIFECYCLE_MANIFEST\" --bin oat-agents -- \"$@\"\n}\n");
    let env_file = root.join("env.sh");
    fs::write(&env_file, shell)?;
    // The lab persists so a person can inspect it after each command; no verdict is generated.
    let _kept_root = world.scratch.keep();
    println!("Prepared case {case}. Setup only; manual test has not been performed.");
    println!("source {}", quoted(&env_file.to_string_lossy()));
    println!("Evidence directory: {}", root.display());
    Ok(())
}
