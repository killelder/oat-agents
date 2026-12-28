// SPDX-License-Identifier: MIT
// Copyright (c) 2026 oat-agents contributors

//! A session's lifecycle on the private tmux server, against a scriptable stand-in: how it is
//! named, started, checked, captured and ended, the exact argv each step sends, and how each
//! step treats a failing or missing tmux. No real tmux is needed.

use oat_agents::environment::TestEnvironment;
use oat_agents::error::{codes, to_failure};
use oat_agents::session::tmux::Tmux;
use std::path::{Path, PathBuf};

/// A tmux stand-in. Every call appends its argv to `calls.log`, one call per line with the
/// arguments separated by U+001F, so an argument containing spaces stays one argument. For a
/// subcommand `<sub>` (the argument after `-L <socket>`), `stdout-<sub>` / `stderr-<sub>` are
/// printed and `exit-<sub>` is the exit status when present.
struct FakeTmux {
    dir: tempfile::TempDir,
}

impl FakeTmux {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("tmux");
        std::fs::write(
            &script,
            concat!(
                "#!/bin/sh\n",
                "dir=\"$(dirname \"$0\")\"\n",
                "printf '%s\\037' \"$@\" >> \"$dir/calls.log\"\n",
                "printf '\\n' >> \"$dir/calls.log\"\n",
                "sub=\"$3\"\n",
                "if [ -f \"$dir/stdout-$sub\" ]; then cat \"$dir/stdout-$sub\"; fi\n",
                "if [ -f \"$dir/stderr-$sub\" ]; then cat \"$dir/stderr-$sub\" >&2; fi\n",
                "if [ -f \"$dir/exit-$sub\" ]; then exit \"$(cat \"$dir/exit-$sub\")\"; fi\n",
                "exit 0\n",
            ),
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        // A test running in parallel may fork while the script is open for writing; until that
        // child execs, Linux refuses to run the script ("Text file busy"). Once it has run, it
        // is never opened for writing again, so wait for one successful run.
        while std::process::Command::new(&script)
            .output()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::ExecutableFileBusy)
        {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let _ = std::fs::remove_file(dir.path().join("calls.log"));
        Self { dir }
    }

    fn command(&self) -> PathBuf {
        self.dir.path().join("tmux")
    }

    fn tmux(&self) -> Tmux {
        Tmux::from_env(&env_with(&self.command().to_string_lossy(), "oat-test"))
    }

    fn on(&self, sub: &str, exit: i32, stdout: &str, stderr: &str) {
        std::fs::write(self.dir.path().join(format!("exit-{sub}")), exit.to_string()).unwrap();
        std::fs::write(self.dir.path().join(format!("stdout-{sub}")), stdout).unwrap();
        std::fs::write(self.dir.path().join(format!("stderr-{sub}")), stderr).unwrap();
    }

    fn calls(&self) -> Vec<Vec<String>> {
        std::fs::read_to_string(self.dir.path().join("calls.log"))
            .unwrap_or_default()
            .lines()
            .map(|line| line.split('\u{1f}').filter(|a| !a.is_empty()).map(str::to_string).collect())
            .collect()
    }
}

fn env_with(command: &str, socket: &str) -> TestEnvironment {
    TestEnvironment::new(PathBuf::from("/nonexistent-home"))
        .with_var("OAT_TMUX_COMMAND", command)
        .with_var("OAT_TMUX_SOCKET", socket)
}

fn argv(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| s.to_string()).collect()
}

// ---- naming and argv, without running anything ------------------------------------------

#[test]
fn session_name_replaces_both_tmux_separators() {
    assert_eq!(Tmux::session_name("worker-1a2b-w1"), "oat_worker-1a2b-w1");
    assert_eq!(Tmux::session_name("a.b:c"), "oat_a_b_c");
    assert_eq!(Tmux::session_name("..::"), "oat_____");
    assert_eq!(Tmux::session_name(""), "oat_");
}

#[test]
fn session_names_of_distinct_hash_ids_stay_distinct_unless_only_separators_differ() {
    assert_ne!(Tmux::session_name("worker-1a2b-w1"), Tmux::session_name("worker-1a2c-w1"));
    // `.` and `:` collapse onto `_`; hash_ids never contain them (their name part is
    // sanitized), so this only documents the boundary of the mapping.
    assert_eq!(Tmux::session_name("a.b"), Tmux::session_name("a_b"));
}

#[test]
fn defaults_are_the_tmux_binary_on_the_oat_socket() {
    let tmux = Tmux::from_env(&TestEnvironment::new(PathBuf::from("/nonexistent-home")));
    assert_eq!(tmux.attach_command("oat_x"), "tmux -L oat attach -t oat_x");
}

#[test]
fn attach_command_names_the_private_socket() {
    let tmux = Tmux::from_env(&env_with("/opt/bin/tmux", "oat-test"));
    assert_eq!(tmux.attach_command("oat_meta-1a2b-r"), "/opt/bin/tmux -L oat-test attach -t oat_meta-1a2b-r");
}

#[test]
fn launch_argv_is_detached_in_the_worktree_with_each_variable_and_the_command_last() {
    let tmux = Tmux::from_env(&env_with("tmux", "s"));
    let vars = vec![
        ("OAT_RUN_ID".to_string(), "run-a".to_string()),
        ("OAT_MODEL".to_string(), "a model=with spaces".to_string()),
    ];
    let args = tmux.launch_argv("oat_x", Path::new("/w/t"), &vars, "/d/launch.sh");
    assert_eq!(
        args,
        argv(&[
            "-L", "s", "new-session", "-d", "-s", "oat_x", "-c", "/w/t",
            "-e", "OAT_RUN_ID=run-a", "-e", "OAT_MODEL=a model=with spaces",
            "--", "/d/launch.sh",
        ])
    );
}

#[test]
fn launch_argv_with_no_variables_has_no_e_flag() {
    let tmux = Tmux::from_env(&env_with("tmux", "s"));
    let args = tmux.launch_argv("oat_x", Path::new("/w"), &[], "cmd");
    assert!(!args.contains(&"-e".to_string()));
    assert_eq!(args.last().unwrap(), "cmd");
    assert_eq!(args[args.len() - 2], "--");
}

// ---- a missing tmux ---------------------------------------------------------------------

#[test]
fn every_lifecycle_step_reports_a_missing_tmux_as_tmux_missing() {
    let tmux = Tmux::from_env(&env_with("/nonexistent/bin/tmux", "s"));
    let results = [
        ("check_available", tmux.check_available().map(|_| ())),
        ("session_alive", tmux.session_alive("oat_x").map(|_| ())),
        ("start_session", tmux.start_session("oat_x", Path::new("/"), &[], "true")),
        ("kill_session", tmux.kill_session("oat_x")),
        ("capture_pane", tmux.capture_pane("oat_x").map(|_| ())),
    ];
    for (name, result) in results {
        let failure = to_failure(&result.expect_err(name));
        assert_eq!(failure.code, codes::TMUX_MISSING, "{name}");
        assert!(failure.message.contains("/nonexistent/bin/tmux"), "{name}: {}", failure.message);
    }
}

// ---- session lifecycle ------------------------------------------------------------------

#[test]
fn check_available_tolerates_a_server_with_no_sessions() {
    let fake = FakeTmux::new();
    fake.on("list-sessions", 1, "", "no server running on /tmp/tmux-501/oat-test");
    fake.tmux().check_available().unwrap();
    assert_eq!(fake.calls(), vec![argv(&["-L", "oat-test", "list-sessions"])]);
}

#[test]
fn start_session_sends_the_launch_argv() {
    let fake = FakeTmux::new();
    let tmux = fake.tmux();
    let vars = vec![("K".to_string(), "v w".to_string())];
    tmux.start_session("oat_x", Path::new("/w"), &vars, "/d/launch.sh").unwrap();
    assert_eq!(fake.calls(), vec![tmux.launch_argv("oat_x", Path::new("/w"), &vars, "/d/launch.sh")]);
}

#[test]
fn start_session_reports_tmux_s_refusal() {
    let fake = FakeTmux::new();
    fake.on("new-session", 1, "", "duplicate session: oat_x");
    let failure = to_failure(&fake.tmux().start_session("oat_x", Path::new("/w"), &[], "c").unwrap_err());
    assert_eq!(failure.code, codes::INTERNAL_ERROR);
    assert!(failure.message.contains("duplicate session: oat_x"), "{}", failure.message);
}

#[test]
fn session_alive_follows_has_session_s_exit_status() {
    let fake = FakeTmux::new();
    assert!(fake.tmux().session_alive("oat_x").unwrap());
    fake.on("has-session", 1, "", "can't find session: oat_x");
    assert!(!fake.tmux().session_alive("oat_x").unwrap());
    assert_eq!(fake.calls()[0], argv(&["-L", "oat-test", "has-session", "-t", "oat_x"]));
}

#[test]
fn kill_session_succeeds_even_when_the_session_is_already_gone() {
    let fake = FakeTmux::new();
    fake.on("kill-session", 1, "", "can't find session: oat_x");
    fake.tmux().kill_session("oat_x").unwrap();
    assert_eq!(fake.calls(), vec![argv(&["-L", "oat-test", "kill-session", "-t", "oat_x"])]);
}

#[test]
fn capture_pane_returns_the_screen_and_ignores_the_exit_status() {
    let fake = FakeTmux::new();
    fake.on("capture-pane", 0, "line 1\nline 2\n", "");
    assert_eq!(fake.tmux().capture_pane("oat_x").unwrap(), "line 1\nline 2\n");
    fake.on("capture-pane", 1, "", "can't find pane");
    assert_eq!(fake.tmux().capture_pane("oat_x").unwrap(), "", "a dead session reads as empty");
}
