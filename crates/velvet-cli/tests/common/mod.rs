//! Helpers shared by the CLI's integration tests.
//!
//! Every run passes `--data <dir>` and clears the variables that would point
//! the CLI at real data or real credentials, except those a test sets.

#![allow(dead_code)]

use assert_cmd::Command;
use std::path::Path;

/// Variables the CLI reads; cleared from every child unless a test sets them.
/// (`velvet taskwarrior` also reads `HOME` and `USERPROFILE`: its tests point
/// them at temp dirs.)
pub const ENV: [&str; 9] = [
    "VELVET_DATA",
    "VELVET_TOKEN",
    "VELVET_KEY",
    "VELVET_SERVER",
    "VELVET_CLIENT_ID",
    "VELVET_KEY_FORMAT",
    "TASKRC",
    "TASKDATA",
    "XDG_CONFIG_HOME",
];

pub fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(f)
}

/// What one run printed.
#[derive(Debug)]
pub struct Out {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Out {
    pub fn all(&self) -> String {
        format!("{}\n{}", self.stdout, self.stderr)
    }
}

/// The secrets a data dir holds: its session token, Taskwarrior's token, and
/// its key and a rotation's pending key, raw and (with `words`) as 24 words.
fn dir_secrets(data: &Path, words: bool) -> Vec<String> {
    let read = |f: &str| {
        std::fs::read_to_string(data.join(f))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let mut keys: Vec<String> = read("encryption.key").into_iter().collect();
    if let Some(p) = read("encryption.key.pending") {
        // A test may damage the file on purpose: then there's no key to find.
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&p)
            && let Some(k) = v["key"].as_str()
        {
            keys.push(k.to_string());
        }
    }
    let mut out: Vec<String> = read("session.token").into_iter().collect();
    if let Some(rc) = read("taskwarrior.rc")
        && let Some(url) = rc.lines().find_map(|l| l.strip_prefix("sync.server.url="))
        && let Some(token) = url.trim_end_matches('/').rsplit('/').next()
    {
        out.push(token.to_string());
    }
    for k in keys {
        if words && let Ok(p) = velvet_core::key::parse_key(&k) {
            out.push(p.key.to_words());
        }
        out.push(k);
    }
    out
}

/// Secrets a test learned from an output it allowed (a pairing grant, a new
/// token, a new password): no later run may print them.
static REMEMBERED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Checks `s` in every later run (of any test in this binary).
pub fn remember_secret(s: &str) {
    REMEMBERED.lock().unwrap().push(s.trim().to_string());
}

/// Runs `velvet --data <data> <args>` with `stdin` and `env`, and checks that
/// no session token or raw key (the dir's, before and after, and any set in
/// `env`) appears in what it printed.
pub fn run_env(data: &Path, args: &[&str], stdin: &str, env: &[(&str, &str)]) -> Out {
    run_allowing(data, args, stdin, env, &[])
}

/// [`run_env`], except that the secrets in `allowed` may be printed (the
/// command's purpose is to show them: `pair`, `key show --raw`).
pub fn run_allowing(
    data: &Path,
    args: &[&str],
    stdin: &str,
    env: &[(&str, &str)],
    allowed: &[&str],
) -> Out {
    // The words of a key the dir holds before the run: a run that makes a
    // key (login, rotate) shows the new one's words once, on purpose.
    let mut secrets = dir_secrets(data, true);
    secrets.push(velvet_core::test_support::TEST_PASSWORD.to_string());
    secrets.extend(REMEMBERED.lock().unwrap().iter().cloned());
    let mut cmd = Command::cargo_bin("velvet").unwrap();
    for v in ENV {
        cmd.env_remove(v);
    }
    for (k, v) in env {
        cmd.env(k, v);
        if matches!(*k, "VELVET_TOKEN" | "VELVET_KEY") {
            secrets.push(v.to_string());
        }
    }
    let out = cmd
        .arg("--data")
        .arg(data)
        .args(args)
        .write_stdin(stdin.to_string())
        .output()
        .unwrap();
    secrets.extend(dir_secrets(data, false));
    let out = Out {
        code: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8(out.stdout).unwrap(),
        stderr: String::from_utf8(out.stderr).unwrap(),
    };
    for s in secrets.iter().filter(|s| !allowed.contains(&s.as_str())) {
        assert!(
            !out.all().contains(s),
            "velvet {args:?} printed a secret:\n{}",
            out.all()
        );
    }
    out
}

/// Runs `velvet --data <data> <args>` with no terminal at all (on Windows a
/// detached process, so `CONIN$` can't open), feeding `stdin`. `None` on unix
/// when this test process has a terminal (`/dev/tty` opens), so the child
/// would too.
pub fn run_without_tty(data: &Path, args: &[&str], stdin: &str) -> Option<Out> {
    use std::io::Write;
    #[cfg(not(windows))]
    if std::fs::File::open("/dev/tty").is_ok() {
        eprintln!("this test needs a process without a terminal; skipping");
        return None;
    }
    let bin = assert_cmd::cargo::cargo_bin("velvet");
    let mut cmd = std::process::Command::new(bin);
    for v in ENV {
        cmd.env_remove(v);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        cmd.creation_flags(DETACHED_PROCESS);
    }
    let mut child = cmd
        .arg("--data")
        .arg(data)
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    Some(Out {
        code: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8(out.stdout).unwrap(),
        stderr: String::from_utf8(out.stderr).unwrap(),
    })
}

pub fn run(data: &Path, args: &[&str], stdin: &str) -> Out {
    run_env(data, args, stdin, &[])
}

/// Runs and expects success; stdout.
pub fn ok(data: &Path, args: &[&str]) -> String {
    ok_in(data, args, "")
}

pub fn ok_in(data: &Path, args: &[&str], stdin: &str) -> String {
    let out = run(data, args, stdin);
    assert_eq!(out.code, 0, "velvet {args:?} failed:\n{}", out.all());
    out.stdout
}

/// Runs and expects exit 1; stderr.
pub fn fail(data: &Path, args: &[&str]) -> String {
    fail_in(data, args, "")
}

pub fn fail_in(data: &Path, args: &[&str], stdin: &str) -> String {
    let out = run(data, args, stdin);
    assert_eq!(out.code, 1, "velvet {args:?} didn't exit 1:\n{}", out.all());
    out.stderr
}

pub fn json(data: &Path, args: &[&str]) -> serde_json::Value {
    let mut all = vec!["--json"];
    all.extend_from_slice(args);
    serde_json::from_str(&ok(data, &all)).expect("valid json")
}

/// `velvet login --server <server> --email <email> <extra>`, answering the
/// password prompt and then each of `answers`.
pub fn login(data: &Path, server: &str, email: &str, answers: &[&str], extra: &[&str]) -> Out {
    let mut args = vec![
        "login",
        "--server",
        server,
        "--email",
        email,
        "--device-name",
        "cli test",
    ];
    args.extend_from_slice(extra);
    let mut stdin = format!("{}\n", velvet_core::test_support::TEST_PASSWORD);
    for a in answers {
        stdin.push_str(a);
        stdin.push('\n');
    }
    run(data, &args, &stdin)
}

/// [`login`] that must succeed.
pub fn login_ok(data: &Path, server: &str, email: &str, answers: &[&str], extra: &[&str]) -> Out {
    let out = login(data, server, email, answers, extra);
    assert_eq!(out.code, 0, "login failed:\n{}", out.all());
    out
}

/// The first line of `server.url`.
pub fn saved_server(data: &Path) -> String {
    std::fs::read_to_string(data.join("server.url"))
        .unwrap()
        .lines()
        .next()
        .unwrap()
        .to_string()
}

/// The host (and port) of a URL.
pub fn host(url: &str) -> String {
    url.split_once("://")
        .map_or(url, |(_, r)| r)
        .split('/')
        .next()
        .unwrap()
        .to_string()
}
