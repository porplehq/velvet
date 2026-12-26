//! `velvet taskwarrior`, against a velvet-server of each test's own (skipped
//! locally when `target/debug/velvet-server` is missing). Every run points
//! `HOME`, `USERPROFILE`, `XDG_CONFIG_HOME` and `TASKRC` at temp files, so
//! no test reads or writes a real taskrc.

mod common;

use common::*;
use std::path::{Path, PathBuf};
use velvet_core::account::{AccountApi, ReqwestHttp};
use velvet_core::key::parse_key;
use velvet_core::test_support::{Account, VelvetServer, spawn_velvet_server};

const DONE: &str = "Taskwarrior is set up. Run `task sync`.";
const FIRST_LINE: &str = "# Written by velvet taskwarrior. Run it again to replace this file.";
/// The lines that hide Velvet's records, after the three sync settings,
/// without a `task` to ask for the user's own report filters.
const HIDING: &str = "uda.velvet_kind.type=string
uda.velvet_kind.label=Velvet
uda.velvet_name.type=string
uda.velvet_name.label=Velvet list
uda.velvet_nag.type=numeric
uda.velvet_nag.label=Keep reminding
report.active.filter=(+PENDING -WAITING +ACTIVE) velvet_kind.none:
report.all.filter=velvet_kind.none:
report.blocked.filter=(+PENDING -WAITING +BLOCKED) velvet_kind.none:
report.blocking.filter=(+PENDING -WAITING +BLOCKING) velvet_kind.none:
report.completed.filter=(status:completed -WAITING) velvet_kind.none:
report.list.filter=(+PENDING -WAITING) velvet_kind.none:
report.long.filter=(+PENDING -WAITING) velvet_kind.none:
report.ls.filter=(+PENDING -WAITING) velvet_kind.none:
report.minimal.filter=(+PENDING -WAITING) velvet_kind.none:
report.newest.filter=(+PENDING -WAITING) velvet_kind.none:
report.next.filter=(+PENDING -WAITING limit:page) velvet_kind.none:
report.oldest.filter=(+PENDING -WAITING) velvet_kind.none:
report.overdue.filter=(+PENDING -WAITING +OVERDUE) velvet_kind.none:
report.ready.filter=(+READY) velvet_kind.none:
report.recurring.filter=((+PENDING -WAITING +CHILD) or (status:recurring -WAITING +PARENT)) velvet_kind.none:
report.unblocked.filter=(+PENDING -WAITING -BLOCKED) velvet_kind.none:
report.waiting.filter=(+WAITING) velvet_kind.none:
";
const REQUIREMENT: &str = "Velvet needs Taskwarrior 3.6 or later";
const STRONG: &str = "vX9#qL2!mZ7$wR4@tK8%";
const STRONG_TOO: &str = "pQ7&nW3^kD9*hJ5!yB2(";

/// A CLI device signed in to a new account whose key it generated: the
/// data dir, the account and the raw key.
fn cli_device(srv: &VelvetServer) -> (tempfile::TempDir, Account, String) {
    let acct = block_on(Account::new(srv));
    let d = tempfile::tempdir().unwrap();
    login_ok(d.path(), &srv.url, &acct.email, &[""], &[]);
    let raw = std::fs::read_to_string(d.path().join("encryption.key"))
        .unwrap()
        .trim()
        .to_string();
    parse_key(&raw).unwrap();
    (d, acct, raw)
}

/// A home of its own: `home/.taskrc` (made by [`Home::with_taskrc`]),
/// `xdg/` for `XDG_CONFIG_HOME`.
struct Home {
    _dir: tempfile::TempDir,
    home: PathBuf,
    xdg: PathBuf,
    taskrc: Option<PathBuf>,
}

impl Home {
    fn new() -> Home {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let xdg = dir.path().join("xdg");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&xdg).unwrap();
        Home {
            _dir: dir,
            home,
            xdg,
            taskrc: None,
        }
    }

    /// With `$TASKRC` set to `home/named.rc`, holding `text`.
    fn with_taskrc(text: &str) -> Home {
        let mut h = Home::new();
        let p = h.home.join("named.rc");
        std::fs::write(&p, text).unwrap();
        h.taskrc = Some(p);
        h
    }

    fn env(&self) -> Vec<(&'static str, String)> {
        let s = |p: &Path| p.to_string_lossy().into_owned();
        let taskrc = self
            .taskrc
            .clone()
            .unwrap_or_else(|| self.home.join("missing.rc"));
        vec![
            ("HOME", s(&self.home)),
            ("USERPROFILE", s(&self.home)),
            ("XDG_CONFIG_HOME", s(&self.xdg)),
            ("TASKRC", s(&taskrc)),
            // No `task` unless a test puts a fake one here (`fake_task`).
            ("PATH", s(&self.home.join("bin"))),
        ]
    }

    fn taskrc_text(&self) -> String {
        std::fs::read_to_string(self.taskrc.as_ref().unwrap()).unwrap()
    }
}

fn tw(data: &Path, home: &Home, args: &[&str], stdin: &str) -> Out {
    let env = home.env();
    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let mut all = vec!["taskwarrior"];
    all.extend_from_slice(args);
    run_env(data, &all, stdin, &env)
}

fn tw_ok(data: &Path, home: &Home, args: &[&str]) -> Out {
    let out = tw(data, home, args, "");
    assert_eq!(out.code, 0, "{}", out.all());
    out
}

fn tw_json(data: &Path, home: &Home, args: &[&str]) -> serde_json::Value {
    let mut all = vec!["--json", "taskwarrior"];
    all.extend_from_slice(args);
    let env = home.env();
    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let out = run_env(data, &all, "", &env);
    assert_eq!(out.code, 0, "{}", out.all());
    serde_json::from_str(&out.stdout).expect("valid json")
}

fn rc_file(data: &Path) -> PathBuf {
    data.join("taskwarrior.rc")
}

/// The line `velvet taskwarrior` adds to the taskrc.
fn include(data: &Path) -> String {
    format!(
        "include {}",
        std::path::absolute(rc_file(data)).unwrap().display()
    )
}

/// The token in the rc file's `sync.server.url`, which must be
/// `<server>/s/<token>/`.
fn rc_token(data: &Path, server: &str) -> String {
    let rc = std::fs::read_to_string(rc_file(data)).unwrap();
    let url = rc
        .lines()
        .find_map(|l| l.strip_prefix("sync.server.url="))
        .expect("sync.server.url");
    let token = url
        .strip_prefix(&format!("{server}/s/"))
        .and_then(|t| t.strip_suffix('/'))
        .unwrap_or_else(|| panic!("{url} is <server>/s/<token>/"));
    assert_eq!(token.len(), 43, "{url}");
    token.to_string()
}

/// The ids of the account's tokens named Taskwarrior.
fn taskwarrior_tokens(a: &Account) -> Vec<i64> {
    let api = AccountApi::new(a.server.clone(), ReqwestHttp::new().unwrap());
    block_on(api.sessions(&a.session))
        .unwrap()
        .into_iter()
        .filter(|s| s.kind == "token" && s.name == "Taskwarrior")
        .map(|s| s.id)
        .collect()
}

#[test]
fn writes_rc_and_include_with_yes() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let (d, acct, raw) = cli_device(&srv);
    let d = d.path();
    let before = "data.location=~/.task\n";
    let home = Home::with_taskrc(before);
    let out = tw_ok(d, &home, &["--yes"]);
    assert!(out.stdout.contains(DONE), "{}", out.all());

    let rc = std::fs::read_to_string(rc_file(d)).unwrap();
    let token = rc_token(d, &srv.url);
    assert_eq!(
        rc,
        format!(
            "{FIRST_LINE}\nsync.server.url={}/s/{token}/\nsync.server.client_id={}\nsync.encryption_secret={raw}\n{HIDING}",
            srv.url, acct.client_id
        )
    );
    assert_eq!(
        home.taskrc_text(),
        format!(
            "{before}# Velvet sync (velvet taskwarrior)\n{}\n",
            include(d)
        )
    );
    let devices = ok(d, &["devices"]);
    assert!(devices.contains("Taskwarrior"), "{devices}");
    assert_eq!(taskwarrior_tokens(&acct).len(), 1);
}

#[test]
fn asks_before_changing_the_taskrc() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let (d, _acct, _) = cli_device(&srv);
    let d = d.path();
    let home = Home::with_taskrc("x=1\n");
    let out = tw(d, &home, &[], "n\n");
    assert_eq!(out.code, 0, "{}", out.all());
    let asked = format!(
        "Add this line to {}?",
        home.taskrc.as_ref().unwrap().display()
    );
    assert!(out.all().contains(&asked), "{}", out.all());
    assert!(out.all().contains(&include(d)), "{}", out.all());
    assert!(!out.stdout.contains(DONE), "{}", out.all());
    assert_eq!(home.taskrc_text(), "x=1\n");

    let out = tw(d, &home, &[], "y\n");
    assert_eq!(out.code, 0, "{}", out.all());
    assert!(out.stdout.contains(DONE), "{}", out.all());
    assert!(home.taskrc_text().ends_with(&format!("{}\n", include(d))));

    // The line is there: nothing to ask.
    let out = tw(d, &home, &[], "");
    assert_eq!(out.code, 0, "{}", out.all());
    assert!(!out.all().contains(&asked), "{}", out.all());
    assert!(out.stdout.contains(DONE), "{}", out.all());
    assert_eq!(home.taskrc_text().matches(&include(d)).count(), 1);
}

#[test]
fn rerun_replaces_the_token() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let (d, acct, _) = cli_device(&srv);
    let d = d.path();
    let home = Home::with_taskrc("");
    let first = tw_json(d, &home, &["--yes"]);
    assert_eq!(first["taskrc_changed"], true);
    let first_token = rc_token(d, &srv.url);
    let second = tw_json(d, &home, &["--yes"]);
    assert_eq!(second["taskrc_changed"], false);
    assert_ne!(first["token_id"], second["token_id"]);
    assert_ne!(rc_token(d, &srv.url), first_token);
    assert_eq!(
        taskwarrior_tokens(&acct),
        [second["token_id"].as_i64().unwrap()]
    );
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(d.join("taskwarrior.json")).unwrap())
            .unwrap();
    assert_eq!(saved, serde_json::json!({ "token_id": second["token_id"] }));
    assert_eq!(home.taskrc_text().matches(&include(d)).count(), 1);
}

#[test]
fn rerun_after_manual_revoke() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let (d, acct, _) = cli_device(&srv);
    let d = d.path();
    let home = Home::with_taskrc("");
    let first = tw_json(d, &home, &["--yes"]);
    let id = first["token_id"].as_i64().unwrap().to_string();
    ok(d, &["devices", "revoke", &id]);
    assert!(taskwarrior_tokens(&acct).is_empty());
    let second = tw_json(d, &home, &["--yes"]);
    assert_eq!(
        taskwarrior_tokens(&acct),
        [second["token_id"].as_i64().unwrap()]
    );
}

#[test]
fn no_taskrc_prints_instructions() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let (d, _acct, _) = cli_device(&srv);
    let d = d.path();
    let home = Home::new();
    let out = tw_ok(d, &home, &["--yes"]);
    assert!(
        out.stdout.contains(
            "No taskrc found (looked at $TASKRC, ~/.taskrc and $XDG_CONFIG_HOME/task/taskrc).\nAdd this line to your taskrc, or run `velvet taskwarrior --print` to see the settings:\n"
        ),
        "{}",
        out.all()
    );
    assert!(out.stdout.contains(&include(d)), "{}", out.all());
    assert!(rc_file(d).exists());
    // Nothing was created in the home.
    assert_eq!(std::fs::read_dir(&home.home).unwrap().count(), 0);
    assert_eq!(std::fs::read_dir(&home.xdg).unwrap().count(), 0);

    let v = tw_json(d, &home, &["--yes"]);
    assert_eq!(v["taskrc"], serde_json::Value::Null);
    assert_eq!(v["taskrc_changed"], false);
}

#[test]
fn print_writes_no_file() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let (d, acct, raw) = cli_device(&srv);
    let d = d.path();
    let home = Home::with_taskrc("");
    let env = home.env();
    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let out = run_allowing(d, &["taskwarrior", "--print"], "", &env, &[&raw]);
    assert_eq!(out.code, 0, "{}", out.all());
    let lines: Vec<&str> = out.stdout.lines().collect();
    assert_eq!(lines.len(), 26, "{}", out.all());
    let url = lines[0].strip_prefix("sync.server.url=").unwrap();
    assert!(url.starts_with(&format!("{}/s/", srv.url)) && url.ends_with('/'));
    assert_eq!(
        lines[1],
        format!("sync.server.client_id={}", acct.client_id)
    );
    assert_eq!(lines[2], format!("sync.encryption_secret={raw}"));
    assert_eq!(format!("{}\n", lines[3..].join("\n")), HIDING);
    assert!(out.stderr.contains(REQUIREMENT), "{}", out.all());
    assert!(!rc_file(d).exists());
    assert_eq!(home.taskrc_text(), "");
    let id = taskwarrior_tokens(&acct);
    assert_eq!(id.len(), 1);
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(d.join("taskwarrior.json")).unwrap())
            .unwrap();
    assert_eq!(saved["token_id"], id[0]);

    // A second --print replaces the first token.
    let out = run_allowing(d, &["taskwarrior", "--print"], "", &env, &[&raw]);
    assert_eq!(out.code, 0, "{}", out.all());
    let again = taskwarrior_tokens(&acct);
    assert_eq!(again.len(), 1);
    assert_ne!(again, id);
}

#[test]
fn json_never_shows_secrets() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let (d, _acct, raw) = cli_device(&srv);
    let d = d.path();
    let home = Home::with_taskrc("x=1\n");
    // Without --yes it doesn't ask, and leaves the taskrc alone.
    let v = tw_json(d, &home, &[]);
    assert_eq!(v["taskrc_changed"], false);
    assert_eq!(home.taskrc_text(), "x=1\n");
    let token = rc_token(d, &srv.url);
    let text = v.to_string();
    assert!(!text.contains(&token) && !text.contains(&raw), "{text}");
    assert_eq!(
        v,
        serde_json::json!({
            "rc_file": std::path::absolute(rc_file(d)).unwrap().to_string_lossy(),
            "token_id": v["token_id"].as_i64().unwrap(),
            "token_name": "Taskwarrior",
            "taskrc": home.taskrc.as_ref().unwrap().to_string_lossy(),
            "taskrc_changed": false,
        })
    );

    let v = tw_json(d, &home, &["--yes"]);
    assert_eq!(v["taskrc_changed"], true);
    let text = v.to_string();
    let token = rc_token(d, &srv.url);
    assert!(!text.contains(&token) && !text.contains(&raw), "{text}");
}

#[test]
fn print_conflicts_with_json_and_yes() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let (d, acct, _) = cli_device(&srv);
    let d = d.path();
    let home = Home::with_taskrc("");
    for args in [
        &["--json", "taskwarrior", "--print"][..],
        &["taskwarrior", "--print", "--yes"],
    ] {
        let env = home.env();
        let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let out = run_env(d, args, "", &env);
        assert_ne!(out.code, 0, "{args:?}: {}", out.all());
        assert!(out.stderr.contains("cannot be used with"), "{}", out.all());
    }
    assert!(taskwarrior_tokens(&acct).is_empty());
    assert!(!rc_file(d).exists());
}

#[test]
fn print_keeps_local_rc_working() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let (d, acct, raw) = cli_device(&srv);
    let d = d.path();
    let home = Home::with_taskrc("");
    tw_ok(d, &home, &["--yes"]);
    let first = rc_token(d, &srv.url);
    // The new token is printed on purpose, and the rc file holds it after
    // the run, so this run skips `run_env`'s check and checks stderr here.
    let mut cmd = assert_cmd::Command::cargo_bin("velvet").unwrap();
    for v in ENV {
        cmd.env_remove(v);
    }
    for (k, v) in home.env() {
        cmd.env(k, v);
    }
    let out = cmd
        .arg("--data")
        .arg(d)
        .args(["taskwarrior", "--print"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8(out.stdout).unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    let second = rc_token(d, &srv.url);
    assert_ne!(second, first);
    for secret in [&first, &second, &raw] {
        assert!(!stderr.contains(secret.as_str()), "{stderr}");
    }
    let rc = std::fs::read_to_string(rc_file(d)).unwrap();
    assert_eq!(rc, format!("{FIRST_LINE}\n{stdout}"));
    assert!(stdout.contains(&format!("/s/{second}/")), "{stdout}");
    assert_eq!(taskwarrior_tokens(&acct).len(), 1);
}

#[test]
fn needs_a_device_session() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let (d, acct, _) = cli_device(&srv);
    let d = d.path();
    let home = Home::with_taskrc("");
    let mut env = home.env();
    env.push(("VELVET_TOKEN", acct.session.as_str().to_string()));
    env.push(("VELVET_SERVER", srv.url.clone()));
    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let out = run_env(d, &["taskwarrior", "--yes"], "", &env);
    assert_eq!(out.code, 1, "{}", out.all());
    assert!(out.stderr.contains("unset VELVET_TOKEN"), "{}", out.all());
    assert!(taskwarrior_tokens(&acct).is_empty());
    assert_eq!(home.taskrc_text(), "");
}

#[test]
fn rotate_says_taskwarrior_was_signed_out() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let (d, _acct, _) = cli_device(&srv);
    let d = d.path();
    let home = Home::with_taskrc("");
    tw_ok(d, &home, &["--yes"]);
    let password = format!("{}\n", velvet_core::test_support::TEST_PASSWORD);
    let out = run(d, &["key", "rotate", "--yes"], &password);
    assert_eq!(out.code, 0, "{}", out.all());
    assert!(
        out.stdout.contains(
            "Taskwarrior was signed out. To set it up again, run `velvet taskwarrior`, then `velvet taskwarrior --repair`."
        ),
        "{}",
        out.all()
    );
    assert!(!d.join("taskwarrior.json").exists());
    // Set up again: no earlier token to revoke.
    let out = tw_ok(d, &home, &["--yes"]);
    assert!(out.stdout.contains(DONE), "{}", out.all());

    // A rotation without a Taskwarrior token says nothing about it.
    let (e, _, _) = cli_device(&srv);
    let out = run(e.path(), &["key", "rotate", "--yes"], &password);
    assert_eq!(out.code, 0, "{}", out.all());
    assert!(!out.all().contains("Taskwarrior"), "{}", out.all());
}

#[test]
fn password_change_says_taskwarrior_was_signed_out() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let (d, acct, _) = cli_device(&srv);
    let d = d.path();
    let home = Home::with_taskrc("");
    let v = tw_json(d, &home, &["--yes"]);
    let id = v["token_id"].as_i64().unwrap().to_string();
    remember_secret(STRONG);
    let password = format!("{}\n", velvet_core::test_support::TEST_PASSWORD);

    // Kept: nothing to say.
    let out = run(
        d,
        &["password", "--keep", &id],
        &format!("{password}{STRONG}\n{STRONG}\n"),
    );
    assert_eq!(out.code, 0, "{}", out.all());
    assert!(!out.all().contains("Taskwarrior"), "{}", out.all());

    remember_secret(STRONG_TOO);
    let out = run(
        d,
        &["password"],
        &format!("{STRONG}\n{STRONG_TOO}\n{STRONG_TOO}\n"),
    );
    assert_eq!(out.code, 0, "{}", out.all());
    assert!(
        out.stdout
            .contains("Taskwarrior was signed out. Run `velvet taskwarrior` to set it up again."),
        "{}",
        out.all()
    );
    let devices = ok(d, &["devices"]);
    assert!(!devices.contains("Taskwarrior"), "{devices}");
    assert!(signed_out(&acct));
}

fn signed_out(a: &Account) -> bool {
    let api = AccountApi::new(a.server.clone(), ReqwestHttp::new().unwrap());
    matches!(
        block_on(api.me(&a.session)),
        Err(velvet_core::VelvetError::SignedOut)
    )
}

/// Puts a fake `task` on `home`'s PATH: `--version` prints `version`, and
/// `_get rc.report.<name>.filter` prints the filter `filters` gives for
/// `<name>` (exit 1 for any other). Unix only: on Windows
/// `Command::new("task")` only finds `task.exe`.
#[cfg(unix)]
fn fake_task(home: &Home, version: &str, filters: &[(&str, &str)]) {
    use std::os::unix::fs::PermissionsExt;
    let bin = home.home.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let get: String = filters
        .iter()
        .map(|(report, f)| format!("rc.report.{report}.filter) echo '{f}' ;; "))
        .collect();
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n  --version) echo '{version}' ;;\n  _get) case \"$2\" in {get}*) exit 1 ;; esac ;;\n  *) exit 1 ;;\nesac\n"
    );
    let p = bin.join("task");
    std::fs::write(&p, script).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
#[test]
fn refuses_taskwarrior_below_3_6() {
    // The check comes before anything else, so no server or account.
    let d = tempfile::tempdir().unwrap();
    let home = Home::with_taskrc("x=1\n");
    fake_task(&home, "3.5.0", &[]);
    let out = tw(d.path(), &home, &["--yes"], "");
    assert_ne!(out.code, 0, "{}", out.all());
    assert!(
        out.all()
            .contains("Velvet needs Taskwarrior 3.6 or later (found 3.5.0)"),
        "{}",
        out.all()
    );
    assert!(!rc_file(d.path()).exists());
    assert_eq!(home.taskrc_text(), "x=1\n");
}

#[cfg(unix)]
#[test]
fn taskwarrior_3_6_goes_ahead_and_merges_the_filters() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let (d, _acct, _) = cli_device(&srv);
    let d = d.path();
    let home = Home::with_taskrc("x=1\n");
    fake_task(
        &home,
        "3.6.0",
        &[("all", "project:Home"), ("next", "+PENDING limit:3")],
    );
    let out = tw_ok(d, &home, &["--yes"]);
    assert!(out.stdout.contains(DONE), "{}", out.all());
    assert!(!out.all().contains(REQUIREMENT), "{}", out.all());
    let rc = std::fs::read_to_string(rc_file(d)).unwrap();
    for line in [
        "report.all.filter=(project:Home) velvet_kind.none:",
        "report.next.filter=(+PENDING limit:3) velvet_kind.none:",
        // Not answered: Taskwarrior's default.
        "report.list.filter=(+PENDING -WAITING) velvet_kind.none:",
    ] {
        assert!(rc.contains(&format!("\n{line}\n")), "{rc}");
    }
}

#[test]
fn without_task_it_sets_up_and_prints_the_requirement() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let (d, _acct, _) = cli_device(&srv);
    let d = d.path();
    let home = Home::with_taskrc("x=1\n");
    let out = tw_ok(d, &home, &["--yes"]);
    assert!(out.stdout.contains(DONE), "{}", out.all());
    assert!(out.stdout.contains(REQUIREMENT), "{}", out.all());
    assert!(
        std::fs::read_to_string(rc_file(d))
            .unwrap()
            .ends_with(HIDING)
    );
}

#[test]
fn repair_needs_taskwarrior_here() {
    let d = tempfile::tempdir().unwrap();
    let out = tw(d.path(), &Home::with_taskrc(""), &["--repair"], "");
    assert_eq!(out.code, 1, "{}", out.all());
    assert!(out.stderr.contains("Can't run `task`."), "{}", out.all());
}

/// A `task` 3.6 whose database is `data`, set up for the account `client_id`.
/// `task sync` runs `sync`.
#[cfg(unix)]
fn fake_task_with(home: &Home, data: &Path, client_id: &str, sync: &str) {
    fake_task(home, "3.6.0", &[]);
    let script = format!(
        "#!/bin/sh\ncase \"$*\" in\n  --version) echo 3.6.0 ;;\n  '_get rc.data.location') echo '{}' ;;\n  '_get rc.sync.server.client_id') echo '{client_id}' ;;\n  *' sync') {sync} ;;\n  *) exit 1 ;;\nesac\n",
        data.display()
    );
    std::fs::write(home.home.join("bin/task"), script).unwrap();
}

/// A device stands in for Taskwarrior: its database is one of TaskChampion's.
#[cfg(unix)]
#[test]
fn repairs_after_a_restore() {
    let Some(mut srv) = spawn_velvet_server() else {
        return;
    };
    let acct = block_on(Account::new(&srv));
    let words = acct.key.to_words();
    let (d, t) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (d, t) = (d.path(), t.path());
    ok(d, &["add", "one"]);
    login_ok(d, &srv.url, &acct.email, &[&words], &[]);
    login_ok(t, &srv.url, &acct.email, &[&words], &[]);
    let backup = srv.backup();
    ok(t, &["add", "synced after the backup"]);
    ok(t, &["sync"]);
    ok(t, &["add", "never synced"]);
    let database = t.join("taskchampion.sqlite3");
    let id = acct.client_id.to_string();
    let home = Home::with_taskrc("");

    // Set up for another account.
    fake_task_with(&home, t, &uuid::Uuid::new_v4().to_string(), "exit 1");
    let out = tw(d, &home, &["--repair"], "");
    assert_eq!(out.code, 1, "{}", out.all());
    assert!(
        out.stderr.contains("isn't set up for this account"),
        "{}",
        out.all()
    );

    // Nothing is wrong yet.
    fake_task_with(&home, t, &id, "exit 1");
    let out = tw_ok(d, &home, &["--repair"]);
    assert!(out.stdout.contains("Nothing to repair."), "{}", out.all());
    let v = tw_json(d, &home, &["--repair"]);
    assert_eq!(v, serde_json::json!({ "repaired": false }));

    // `task sync` fails, and its text has the token.
    srv.restore(&backup);
    let before = std::fs::read(&database).unwrap();
    let url = format!("{}/s/{}/v1", srv.url, acct.session.as_str());
    fake_task_with(&home, t, &id, &format!("echo 'no: {url}' >&2; exit 2"));
    let out = tw(d, &home, &["--repair"], "");
    assert_eq!(out.code, 1, "{}", out.all());
    assert!(
        out.stderr.contains("Taskwarrior couldn't sync") && out.stderr.contains("/s/<token>/v1"),
        "{}",
        out.all()
    );
    assert!(!out.all().contains(acct.session.as_str()));
    assert!(std::fs::read(&database).unwrap() == before);

    // A new device's database is what Taskwarrior gets from the server.
    let login = format!(
        "printf '%s\\n' '{}' '{words}' | '{}' --data \"$TASKDATA\" login --server '{}' --email '{}'",
        velvet_core::test_support::TEST_PASSWORD,
        assert_cmd::cargo::cargo_bin("velvet").display(),
        srv.url,
        acct.email,
    );
    fake_task_with(&home, t, &id, &login);
    let out = tw_ok(d, &home, &["--repair"]);
    assert!(
        out.stdout.contains("Taskwarrior syncs again."),
        "{}",
        out.all()
    );
    let names = std::fs::read_dir(t).unwrap();
    let names = names.map(|e| e.unwrap().file_name().into_string().unwrap());
    let kept: Vec<String> = names.filter(|n| n.contains("before-repair")).collect();
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert!(out.stdout.contains(&kept[0]), "{}", out.all());
    assert!(std::fs::read(t.join(&kept[0])).unwrap() == before);
    for data in [d, t] {
        let shown = ok(data, &["show"]);
        for title in ["one", "synced after the backup", "never synced"] {
            assert_eq!(shown.matches(title).count(), 1, "{shown}");
        }
    }
    let out = tw_ok(d, &home, &["--repair"]);
    assert!(out.stdout.contains("Nothing to repair."), "{}", out.all());
}

#[cfg(unix)]
#[test]
fn repair_asks_about_another_accounts_tasks() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let (d, acct, _) = cli_device(&srv);
    let (t, _, _) = cli_device(&srv);
    let (d, t) = (d.path(), t.path());
    ok(t, &["add", "theirs"]);
    ok(t, &["sync"]);
    let before = ok(t, &["show"]);
    let home = Home::with_taskrc("");
    fake_task_with(&home, t, &acct.client_id.to_string(), "exit 1");
    let out = tw(d, &home, &["--repair"], "");
    assert_eq!(out.code, 1, "{}", out.all());
    assert!(
        out.stderr
            .contains("None of Taskwarrior's tasks were ever in this account"),
        "{}",
        out.all()
    );
    assert_eq!(ok(t, &["show"]), before);
    ok(d, &["sync"]);
    assert!(!ok(d, &["show"]).contains("theirs"));
}
