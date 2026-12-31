mod common;

use common::*;
use std::path::Path;
use velvet_core::test_support::{
    Account, VelvetServer, redirect_server, spawn_velvet_server,
    spawn_velvet_server_with_accounts_of,
};

// The sync tests sign in (`velvet login`) and sync the session route. Those
// that need one account on two servers start the second from a copy of the
// first one's account database, as a server move does. Each test has its own
// velvet-server; they are skipped locally when the binary is missing
// (`cargo build -p velvet-server`).

/// A new account on `srv`.
fn account(srv: &VelvetServer) -> Account {
    block_on(Account::new(srv))
}

/// A second server with `from`'s accounts and none of their data (a server
/// they move to), and `a` on it.
fn moved_to(a: &Account, from: &VelvetServer) -> (VelvetServer, Account) {
    let to = spawn_velvet_server_with_accounts_of(from).expect("velvet-server starts");
    let moved = a.moved_to(&to);
    (to, moved)
}

fn velvet(data: &Path, args: &[&str]) -> String {
    ok(data, args)
}

/// Data from a newer Velvet (schema 4) can be read, and nothing else: writes
/// fail with the update message and a non-zero exit.
#[test]
fn newer_schema_data_is_read_only() {
    use std::collections::HashMap;
    let a = tempfile::tempdir().unwrap();
    let a = a.path();
    let record = |pairs: &[(&str, &str)]| -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    };
    block_on(velvet_core::test_support::seed_sqlite(
        a,
        vec![
            (
                velvet_core::keys::META_UUID,
                record(&[
                    ("status", velvet_core::keys::STATUS_META),
                    ("velvet_kind", "settings"),
                    ("velvet_schema", "4"),
                ]),
            ),
            (
                uuid::Uuid::from_u128(1),
                record(&[("description", "from the future"), ("status", "pending")]),
            ),
        ],
    ));
    let shown = velvet(a, &["show"]);
    assert!(shown.contains("from the future"), "{shown}");
    for args in [&["add", "no"][..], &["list-create", "No"]] {
        let out = run(a, args, "");
        assert_eq!(out.code, 1, "{args:?}: {}", out.all());
        assert!(
            out.stderr.contains("Update Velvet to keep syncing"),
            "{args:?}: {}",
            out.all()
        );
    }
    let shown = velvet(a, &["show"]);
    assert!(!shown.contains("no\n") && !shown.contains("No"), "{shown}");
}

#[test]
fn show_prints_date_headings_only_for_date_and_deadline_sorts() {
    let a = tempfile::tempdir().unwrap();
    let a = a.path();
    velvet(a, &["list-create", "Work"]);
    velvet(a, &["add", "old", "--list", "Work", "--date", "2020-01-01"]);
    velvet(a, &["add", "open-ended", "--list", "Work"]);

    let plain = velvet(a, &["show", "Work"]);
    assert!(
        !plain.contains("Past") && !plain.contains("No date"),
        "{plain}"
    );

    velvet(a, &["sort", "Work", "date"]);
    let shown = velvet(a, &["show", "Work"]);
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(lines[0], "Past", "{shown}");
    assert!(lines[1].contains("old"), "{shown}");
    assert_eq!(lines[2], "No date", "{shown}");
    assert!(lines[3].contains("open-ended"), "{shown}");

    let view = json(a, &["show", "Work"]);
    assert_eq!(view["open"][0]["heading"], "Past");
    assert_eq!(view["open"][1]["heading"], "NoDate");

    velvet(a, &["sort", "Work", "my_order"]);
    let view = json(a, &["show", "Work"]);
    assert!(view["open"][0]["heading"].is_null());
}

#[test]
fn starred_follows_its_sort() {
    let a = tempfile::tempdir().unwrap();
    let a = a.path();
    // A list called Starred is still a list.
    velvet(a, &["list-create", "Starred"]);
    velvet(a, &["add", "zebra", "--star", "--date", "2020-01-01"]);
    velvet(a, &["add", "apple", "--star", "--list", "Starred"]);

    // Starred recently, without headings. (Both were starred in the same
    // second, so their order isn't checked here.)
    let recent = velvet(a, &["starred"]);
    assert_eq!(recent.lines().count(), 2, "{recent}");
    assert_eq!(json(a, &["starred"])["sort"], "StarredRecently");

    velvet(a, &["sort", "--starred", "title"]);
    let shown = velvet(a, &["starred"]);
    let lines: Vec<&str> = shown.lines().collect();
    assert!(
        lines[0].contains("apple") && lines[1].contains("zebra"),
        "{shown}"
    );
    let view = json(a, &["starred"]);
    assert_eq!(view["sort"], "Title");

    velvet(a, &["sort", "--starred", "date"]);
    let shown = velvet(a, &["starred"]);
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(lines[0], "Past", "{shown}");
    assert!(lines[1].contains("zebra"), "{shown}");
    assert_eq!(lines[2], "No date", "{shown}");
    assert!(lines[3].contains("apple"), "{shown}");
    let view = json(a, &["starred"]);
    assert_eq!(view["open"][0]["heading"], "Past");

    // The list named Starred keeps its own sort.
    velvet(a, &["sort", "Starred", "title"]);
    let lists = json(a, &["lists"]);
    assert_eq!(lists[1]["name"], "Starred");
    assert_eq!(lists[1]["sort"], "Title");
    assert_eq!(json(a, &["starred"])["sort"], "Date");

    for args in [
        &["sort", "--starred", "my_order"][..],
        &["sort", "--starred", "sideways"],
        &["sort", "Starred", "date", "--starred", "title"],
        &["sort", "Starred"],
    ] {
        let out = run(a, args, "");
        assert_ne!(out.code, 0, "{args:?}: {}", out.all());
    }
    assert_eq!(json(a, &["starred"])["sort"], "Date");
}

#[test]
fn search_groups_by_list_with_filters() {
    let a = tempfile::tempdir().unwrap();
    let a = a.path();
    velvet(a, &["list-create", "Work"]);
    velvet(a, &["list-create", "Home"]);
    let parent = json(a, &["add", "Groceries", "--list", "Home"])["Task"]
        .as_str()
        .unwrap()
        .to_string();
    velvet(a, &["add", "Oat milk", "--parent", &parent]);
    velvet(a, &["add", "Café milk", "--list", "Work"]);
    velvet(
        a,
        &["add", "Call", "--list", "Work", "--details", "about milk"],
    );
    let old = json(a, &["add", "Milk run", "--list", "Work"])["Task"]
        .as_str()
        .unwrap()
        .to_string();
    velvet(a, &["done", &old]);

    // Grouped in the lists' order (Work, then Home), each with its count.
    let shown = velvet(a, &["search", "MILK", "cafe"]);
    assert_eq!(shown.lines().count(), 2, "{shown}");
    let shown = velvet(a, &["search", "milk"]);
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(lines[0], "Work (1)", "{shown}");
    assert!(lines[1].contains("Café milk"), "{shown}");
    assert_eq!(lines[2], "", "{shown}");
    assert_eq!(lines[3], "Home (1)", "{shown}");
    assert!(
        lines[4].contains("Oat milk") && lines[4].contains("Groceries"),
        "{shown}"
    );
    assert_eq!(lines.len(), 5, "{shown}");

    let r = json(
        a,
        &["search", "milk", "--all", "--details", "--list", "work"],
    );
    let groups = r["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 1, "{r}");
    assert_eq!(groups[0]["list"]["name"], "Work");
    assert_eq!(groups[0]["count"], 3);
    assert_eq!(groups[0]["completed"][0]["task"]["title"], "Milk run");
    let r = json(a, &["search", "milk"]);
    assert_eq!(r["groups"][1]["open"][0]["parent_title"], "Groceries");

    let completed = velvet(a, &["search", "milk", "--completed"]);
    assert!(
        completed.contains("Milk run") && !completed.contains("Café"),
        "{completed}"
    );

    // Nothing open in Work by that name: the hints say what would find it.
    let none = velvet(a, &["search", "run", "--list", "Work"]);
    assert!(none.starts_with("No tasks match"), "{none}");
    assert!(none.contains("--all"), "{none}");
    let none = velvet(a, &["search", "about"]);
    assert!(
        none.contains("--details") && !none.contains("--all"),
        "{none}"
    );

    for args in [
        &["search", "milk", "--list", "Nowhere"][..],
        &["search", "milk", "--completed", "--all"],
        &["search"],
    ] {
        let out = run(a, args, "");
        assert_ne!(out.code, 0, "{args:?}: {}", out.all());
    }
}

#[test]
fn agenda_shows_past_today_and_the_next_days() {
    let a = tempfile::tempdir().unwrap();
    let a = a.path();
    velvet(a, &["list-create", "Work"]);
    velvet(a, &["add", "old", "--list", "Work", "--date", "2020-01-01"]);
    velvet(a, &["add", "late", "--deadline", "2020-01-02"]);
    velvet(a, &["add", "far", "--date", "2099-06-01"]);
    let parent = velvet(a, &["add", "parent", "--list", "Work"]);
    velvet(
        a,
        &[
            "add",
            "sub",
            "--parent",
            parent.trim(),
            "--date",
            "2020-01-03",
        ],
    );
    velvet(a, &["add", "undated"]);

    let shown = velvet(a, &["agenda"]);
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(lines.len(), 6, "{shown}");
    assert_eq!(lines[0], "Past", "{shown}");
    assert!(
        lines[1].contains("2020-01-01 old") && lines[1].ends_with("(Work)"),
        "{shown}"
    );
    assert!(
        lines[2].contains("2020-01-02 Deadline: late") && lines[2].ends_with("(My Tasks)"),
        "{shown}"
    );
    assert!(
        lines[3].contains("2020-01-03 sub") && lines[3].ends_with("(Work / parent)"),
        "{shown}"
    );
    assert_eq!(lines[4], "Today", "{shown}");
    assert_eq!(lines[5], "Nothing today", "{shown}");

    // `--days` reaches further; `--json` has the same days.
    let shown = velvet(a, &["agenda", "--days", "100000"]);
    assert!(shown.contains("far"), "{shown}");
    let view = json(a, &["agenda"]);
    let days = view["days"].as_array().unwrap();
    assert_eq!(days.len(), 2, "{view}");
    assert_eq!(days[0]["heading"], "Past");
    assert_eq!(days[0]["rows"][1]["kind"], "Deadline");
    assert_eq!(days[0]["rows"][2]["parent_title"], "parent");
    assert_eq!(days[1]["heading"], "Today");
    let view = json(a, &["agenda", "--days", "100000"]);
    assert_eq!(view["days"].as_array().unwrap().len(), 3, "{view}");
    assert_eq!(view["days"][2]["heading"]["On"], "2099-06-01");
}

#[test]
fn cli_roundtrip() {
    let a = tempfile::tempdir().unwrap();
    let a = a.path();
    velvet(a, &["list-create", "Work"]);
    let added = json(a, &["add", "Buy milk", "--list", "Work", "--star"]);
    let id = added["Task"].as_str().expect("task id").to_string();

    let view = json(a, &["show", "Work"]);
    assert_eq!(view["open"][0]["task"]["title"], "Buy milk");
    assert_eq!(view["open"][0]["task"]["starred"], true);

    velvet(a, &["done", &id[..8]]);
    let view = json(a, &["show", "Work"]);
    assert_eq!(view["open"].as_array().unwrap().len(), 0);
    assert_eq!(view["completed"][0]["title"], "Buy milk");

    let human = velvet(a, &["show", "work"]);
    assert!(human.contains("Completed (1)"), "{human}");

    if let Some(srv) = spawn_velvet_server() {
        velvet(a, &["undone", &id[..8]]);
        let acct = block_on(Account::new(&srv));
        let words = acct.key.to_words();
        login_ok(a, &srv.url, &acct.email, &[&words], &[]);
        let out = velvet(a, &["sync"]);
        assert!(!out.contains(&words) && !out.contains(&acct.key.to_raw()));
        assert!(a.join("last_client_id").exists());

        let b = tempfile::tempdir().unwrap();
        let b = b.path();
        login_ok(b, &srv.url, &acct.email, &[&words], &[]);
        velvet(b, &["sync"]);
        let shown = velvet(b, &["show", "Work"]);
        assert!(shown.contains("Buy milk"), "{shown}");
        let v = json(b, &["show", "Work"]);
        assert_eq!(v["open"][0]["task"]["starred"], true);
        assert_eq!(v["open"].as_array().unwrap().len(), 1);
        assert_eq!(v["completed"].as_array().unwrap().len(), 0);
    }
}

/// `velvet login` with the account's words as the key, on `data`.
fn login_words(data: &Path, srv: &VelvetServer, acct: &Account, extra: &[&str]) -> Out {
    let words = acct.key.to_words();
    login(data, &srv.url, &acct.email, &[&words], extra)
}

#[test]
fn login_without_flag_errors_when_both_have_data() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    velvet(a.path(), &["add", "from a"]);
    let acct = block_on(Account::new(&srv));
    assert_eq!(login_words(a.path(), &srv, &acct, &[]).code, 0);
    velvet(a.path(), &["sync"]);
    velvet(b.path(), &["add", "from b"]);
    let out = login_words(b.path(), &srv, &acct, &[]);
    assert_eq!(out.code, 1, "{}", out.all());
    assert!(
        out.stderr.contains("This account already has tasks and so does this device: rerun `velvet login` with --rejoin"),
        "{}",
        out.all()
    );
    assert!(!b.path().join("session.token").exists());
}

#[test]
fn login_merge_flag_merges() {
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    velvet(a.path(), &["add", "from a"]);
    let acct = block_on(Account::new(&srv));
    assert_eq!(login_words(a.path(), &srv, &acct, &[]).code, 0);
    velvet(a.path(), &["sync"]);
    velvet(b.path(), &["add", "from b"]);
    let out = login_words(b.path(), &srv, &acct, &["--merge"]);
    assert_eq!(out.code, 0, "{}", out.all());
    let shown = velvet(b.path(), &["show"]);
    assert!(
        shown.contains("from a") && shown.contains("from b"),
        "{shown}"
    );
    assert!(b.path().join("last_client_id").exists());
    // A later plain sync works and propagates to a.
    velvet(b.path(), &["sync"]);
    velvet(a.path(), &["sync"]);
    assert!(velvet(a.path(), &["show"]).contains("from b"));
}

#[test]
fn join_flags_are_mutually_exclusive() {
    let a = tempfile::tempdir().unwrap();
    let key = "velvettasks://pair?server=x";
    for pair in [
        ["--merge", "--rejoin"],
        ["--rejoin", "--keep-server"],
        ["--merge", "--keep-server"],
    ] {
        let err = fail(a.path(), &["join", key, pair[0], pair[1]]);
        assert!(err.contains("cannot be used with"), "{pair:?}: {err}");
    }
}

/// The views collapse same-name lists, so two matches cannot be reached by
/// name alone. What was reachable: a hard-coded "my tasks" shortcut that
/// shadowed a real list of that name after My Tasks was renamed.
#[test]
fn resolve_list_my_tasks_shortcut_does_not_shadow_named_list() {
    let a = tempfile::tempdir().unwrap();
    let a = a.path();
    velvet(a, &["list-rename", "My Tasks", "Inbox"]);
    velvet(a, &["list-create", "My Tasks"]);
    velvet(a, &["add", "--list", "my tasks", "x"]);
    assert_eq!(
        json(a, &["show", "My Tasks"])["open"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        json(a, &["show", "Inbox"])["open"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}

#[test]
fn add_parent_unknown_errors() {
    let a = tempfile::tempdir().unwrap();
    velvet(a.path(), &["add", "real"]);
    let err = fail(a.path(), &["add", "--parent", "abcdef12", "x"]);
    assert!(err.contains("no task matches"), "{err}");
    assert!(!velvet(a.path(), &["show"]).contains(" x"));
}

#[test]
fn date_must_be_zero_padded() {
    let a = tempfile::tempdir().unwrap();
    for flag in ["--date", "--deadline"] {
        let err = fail(a.path(), &["add", "x", flag, "2026-1-5"]);
        assert!(err.contains("invalid"), "{err}");
        velvet(a.path(), &["add", "x", flag, "2026-01-05"]);
    }
    fail(a.path(), &["add", "y", "--date", "2026-01-5T09:00"]);
    velvet(a.path(), &["add", "z", "--date", "2026-01-05T09:00"]);
}

#[test]
fn errors_exit_one_with_message() {
    let a = tempfile::tempdir().unwrap();
    assert!(fail(a.path(), &["done", "abcdef"]).contains("no task matches"));
}

#[test]
fn huge_or_negative_reminder_hours_error_without_panic() {
    let a = tempfile::tempdir().unwrap();
    for h in ["99999999999", "-5"] {
        fail(a.path(), &["reminders", "--hours", h]);
    }
}

#[test]
fn nag_and_priority_are_set_shown_and_cleared() {
    let a = tempfile::tempdir().unwrap();
    let a = a.path();
    // Always within the next day, whatever the time zone.
    let date = (chrono::Local::now() + chrono::Duration::hours(2))
        .format("%Y-%m-%dT%H:%M")
        .to_string();
    let args = ["add", "Pills", "--date", &date, "--nag", "15"];
    let id = velvet(a, &[&args[..], &["--priority", "H"]].concat());
    let id = id.trim();
    velvet(a, &["add", "Once", "--date", &date]);

    let task = |id: &str| -> serde_json::Value {
        let v: serde_json::Value = serde_json::from_str(&velvet(a, &["--json", "show"])).unwrap();
        v["open"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["task"].clone())
            .find(|t| t["id"] == id)
            .unwrap()
    };
    let t = task(id);
    assert_eq!((&t["nag"], &t["priority"]), (&15.into(), &"H".into()));
    assert!(t["created"].is_string(), "{t}");
    let r = velvet(a, &["reminders"]);
    assert!(r.contains("Pills (every 15 min)\n"), "{r}");
    assert!(r.contains("Once\n"), "{r}");

    velvet(a, &["edit", id, "--no-nag", "--priority", "L"]);
    let t = task(id);
    assert_eq!((&t["nag"], &t["priority"]), (&().into(), &"L".into()));
    velvet(a, &["edit", id, "--no-priority", "--nag", "60"]);
    let t = task(id);
    assert_eq!((&t["nag"], &t["priority"]), (&60.into(), &().into()));

    assert!(fail(a, &["add", "x", "--nag", "15"]).contains("needs a date"));
    assert!(fail(a, &["edit", id, "--nag", "4"]).contains("5 to 1440"));
    assert!(fail(a, &["edit", id, "--no-date", "--nag", "15"]).contains("needs a date"));
    assert!(fail(a, &["edit", id, "--priority", "high"]).contains("H, M or L"));
}

/// `velvet join` takes setup codes, not keys: a bare key changes nothing.
#[test]
fn join_with_a_bare_key_stores_nothing() {
    let b = tempfile::tempdir().unwrap();
    velvet(b.path(), &["add", "from b"]);
    let key = velvet_core::key::EncryptionKey::generate().to_raw();
    remember_secret(&key);
    let err = fail(b.path(), &["join", "--keep-server", "--", &key]);
    assert!(err.contains("Use `velvet login` with a key"), "{err}");
    assert!(!b.path().join("session.token").exists());
    assert!(!b.path().join("last_client_id").exists());
    assert!(velvet(b.path(), &["show"]).contains("from b"));
}

#[test]
fn restore_brings_an_export_back_into_an_empty_dir() {
    let a = tempfile::tempdir().unwrap();
    let a = a.path();
    velvet(a, &["list-create", "Work"]);
    velvet(a, &["add", "Überweisung", "--list", "Work"]);
    let gone = velvet(a, &["add", "gone"]).trim().to_string();
    velvet(a, &["rm", &gone]);
    let saved = velvet(a, &["export"]);
    let files = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        let path = files.path().join(name);
        std::fs::write(&path, text).unwrap();
        path.to_str().unwrap().to_string()
    };
    let file = files.path().join("tasks.json");
    let file = file.to_str().unwrap().to_string();
    assert_eq!(velvet(a, &["export", &file]), "");
    // A backup already there is never overwritten.
    let before = std::fs::read(&file).unwrap();
    let err = fail(a, &["export", &file]);
    assert!(err.contains("cannot write"), "{err}");
    assert_eq!(std::fs::read(&file).unwrap(), before);
    let records =
        |text: &str| serde_json::from_str::<serde_json::Value>(text).unwrap()["records"].clone();

    let b = tempfile::tempdir().unwrap();
    let b = b.path();
    let cut = write("cut.json", &saved[..saved.len() / 2]);
    let err = fail(b, &["restore", &cut]);
    assert!(err.contains("not valid JSON, or cut off"), "{err}");
    let out = velvet(b, &["restore", &file]);
    assert_eq!(out.trim(), "restored: 1 tasks, 1 lists, 1 deleted tasks");
    assert_eq!(records(&velvet(b, &["export"])), records(&saved));
    let err = fail(b, &["restore", &file]);
    assert!(err.contains("already has tasks or lists"), "{err}");
    assert_eq!(records(&velvet(b, &["export"])), records(&saved));

    let c = tempfile::tempdir().unwrap();
    assert_eq!(
        json(c.path(), &["restore", &file]),
        serde_json::json!({ "tasks": 1, "lists": 1, "deleted_tasks": 1 })
    );

    // Signed in, or signed in once: not an empty device.
    for name in [
        "session.token",
        "account.json",
        "last_client_id",
        "last_account.json",
    ] {
        let d = tempfile::tempdir().unwrap();
        // The test helpers take a session token's text for a secret.
        std::fs::write(d.path().join(name), "not-a-real-token").unwrap();
        let err = fail(d.path(), &["restore", &file]);
        assert!(err.contains("this device has an account"), "{name}: {err}");
        assert!(!velvet(d.path(), &["export"]).contains("gone"));
    }
}

#[test]
fn import_google_lists_repeats_to_recreate() {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../velvet-core/tests/fixtures/google_takeout_2026.json"
    );
    let want = "Re-create these repeats by hand: Repeat test, Sub repeat";

    let a = tempfile::tempdir().unwrap();
    let text = velvet(a.path(), &["import-google", fixture]);
    assert!(
        text.lines().any(|l| l == want),
        "missing repeats line in: {text}"
    );

    let b = tempfile::tempdir().unwrap();
    let out = json(b.path(), &["import-google", fixture]);
    assert_eq!(
        out["repeats"],
        serde_json::json!(["Repeat test", "Sub repeat"])
    );
}

#[test]
fn import_shows_what_it_does_and_adds_once() {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../velvet-core/tests/fixtures/microsoft_todo_small.json"
    );
    let a = tempfile::tempdir().unwrap();
    let args = ["import", "microsoft-to-do", fixture];
    let err = fail(a.path(), &args);
    assert!(err.contains("--yes"), "{err}");
    assert!(!velvet(a.path(), &["export"]).contains("Bins out"));

    let args = ["import", "microsoft-to-do", fixture, "--yes"];
    let text = velvet(a.path(), &args);
    for line in [
        "6 new tasks in 2 lists, 0 already here, 4 completed left out.",
        "  Repeats to set up by hand: Thanksgiving",
        "Added 6 tasks.",
    ] {
        assert!(text.lines().any(|l| l == line), "no {line:?} in: {text}");
    }
    let args = ["import", "microsoft-to-do", fixture, "--completed", "--yes"];
    let out = json(a.path(), &args);
    assert_eq!(
        (&out["tasks"], &out["lists_created"]),
        (&4.into(), &0.into())
    );
}

/// `velvet server` shows the server; it is set by signing in, so
/// `velvet server <url>` says so and saves nothing.
#[test]
fn server_shows_and_points_to_login() {
    let Some(s) = spawn_velvet_server() else {
        return;
    };
    let a = tempfile::tempdir().unwrap();
    let a = a.path();
    assert!(fail(a, &["server"]).contains("no server set"));
    let err = fail(a, &["server", &s.url]);
    assert!(
        err.contains("To set the server, sign in to it: run `velvet login --server <url>`."),
        "{err}"
    );
    assert!(!a.join("server.url").exists());
    let err = fail(a, &["server", &s.url, "--upload"]);
    assert!(err.contains("--upload"), "{err}");
    let acct = block_on(Account::new(&s));
    login_ok(a, &s.url, &acct.email, &[""], &[]);
    assert_eq!(velvet(a, &["server"]).trim(), s.url);
    assert_eq!(json(a, &["server"]), serde_json::json!({ "server": s.url }));
}

/// A server setting that can't be read is reported, not refilled;
/// `velvet login --server <url>` repairs it.
#[test]
fn corrupt_server_setting_is_reported() {
    let Some(s) = spawn_velvet_server() else {
        return;
    };
    let a = tempfile::tempdir().unwrap();
    let a = a.path();
    let acct = block_on(Account::new(&s));
    login_ok(a, &s.url, &acct.email, &[""], &[]);
    std::fs::write(a.join("server.url"), "not a url\n\n").unwrap();
    let err = fail(a, &["sync"]);
    assert!(
        err.contains("the server setting is unreadable: run `velvet login --server <url>`"),
        "{err}"
    );
    assert_eq!(
        std::fs::read_to_string(a.join("server.url")).unwrap(),
        "not a url\n\n"
    );
    // Local commands only warn.
    let out = run(a, &["add", "local"], "");
    assert_eq!(out.code, 0, "{}", out.all());
    assert!(
        out.stderr.contains("the server setting is unreadable"),
        "{}",
        out.all()
    );
    assert!(velvet(a, &["show"]).contains("local"));
    assert!(fail(a, &["server"]).contains("the server setting is unreadable"));
    login_ok(a, &s.url, &acct.email, &[], &[]);
    assert_eq!(saved_server(a), s.url);
    velvet(a, &["sync"]);
}

#[test]
fn fresh_device_login_sets_the_server() {
    let Some(s) = spawn_velvet_server() else {
        return;
    };
    let acct = block_on(Account::new(&s));
    let a = tempfile::tempdir().unwrap();
    let a = a.path();
    assert!(fail(a, &["server"]).contains("no server set"));
    login_ok(a, &s.url, &acct.email, &[""], &[]);
    assert_eq!(velvet(a, &["server"]).trim(), s.url);
    assert_eq!(saved_server(a), s.url);
    // Signing in again takes the saved server.
    velvet(a, &["logout"]);
    let out = run(
        a,
        &["login", "--email", &acct.email],
        &format!("{}\n", velvet_core::test_support::TEST_PASSWORD),
    );
    assert_eq!(out.code, 0, "{}", out.all());
    velvet(a, &["sync"]);
}

#[test]
fn login_unreachable_leaves_setting() {
    let Some(s) = spawn_velvet_server() else {
        return;
    };
    use velvet_core::test_support::http_server;
    let acct = block_on(Account::new(&s));
    let a = tempfile::tempdir().unwrap();
    let a = a.path();
    login_ok(a, &s.url, &acct.email, &[""], &[]);
    let token = std::fs::read_to_string(a.join("session.token")).unwrap();
    let out = login(a, "http://127.0.0.1:1", &acct.email, &[], &[]);
    assert_eq!(out.code, 1, "{}", out.all());
    assert!(
        out.stderr.contains("Couldn't reach that address."),
        "{}",
        out.all()
    );
    // Two-step sign-in: the code is asked for after the password.
    let logins = std::sync::atomic::AtomicUsize::new(0);
    let second = http_server(move |_| {
        let first = logins.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0;
        let body = if first {
            r#"{"error":"second_step_required","message":"Enter the code."}"#
        } else {
            r#"{"error":"wrong_code","message":"That code isn't right."}"#
        };
        format!(
            "HTTP/1.1 401 Unauthorized\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    });
    let out = login(a, &second, &acct.email, &["123456"], &[]);
    assert_eq!(out.code, 1, "{}", out.all());
    assert!(
        out.stderr.contains("That code isn't right."),
        "{}",
        out.all()
    );
    let html = http_server(|_| {
        "HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\n<html>".to_string()
    });
    let out = login(a, &html, &acct.email, &[], &[]);
    assert_eq!(out.code, 1, "{}", out.all());
    assert!(
        out.stderr.contains("That address isn't a Velvet server."),
        "{}",
        out.all()
    );
    assert_eq!(saved_server(a), s.url);
    assert_eq!(
        std::fs::read_to_string(a.join("session.token")).unwrap(),
        token
    );
}

#[test]
fn login_to_an_empty_server_of_the_account_puts_the_tasks_there() {
    let Some(s1) = spawn_velvet_server() else {
        return;
    };
    let a = tempfile::tempdir().unwrap();
    let a = a.path();
    velvet(a, &["add", "from a"]);
    let acct = account(&s1);
    let (s2, moved) = moved_to(&acct, &s1);
    login_ok(a, &s1.url, &acct.email, &[&acct.key.to_words()], &[]);
    velvet(a, &["sync"]);
    let out = login_ok(a, &s2.url, &moved.email, &[], &[]);
    assert!(
        out.all().contains("The server was missing"),
        "{}",
        out.all()
    );
    assert_eq!(saved_server(a), s2.url);
    // A plain sync now works against the new server.
    let out = velvet(a, &["sync"]);
    assert!(out.contains("synced"), "{out}");
}

#[test]
fn upload_then_other_device_signs_in_there() {
    let Some(s1) = spawn_velvet_server() else {
        return;
    };
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let (a, b) = (a.path(), b.path());
    velvet(a, &["add", "from a"]);
    let acct = account(&s1);
    let (s2, moved) = moved_to(&acct, &s1);
    let words = acct.key.to_words();
    login_ok(a, &s1.url, &acct.email, &[&words], &[]);
    login_ok(b, &s1.url, &acct.email, &[&words], &[]);
    // A moves everything to the second server.
    login_ok(a, &s2.url, &moved.email, &[], &["--upload"]);
    velvet(a, &["add", "later on a"]);
    velvet(a, &["sync"]);
    // B signs in there: the histories differ, and nothing is asked.
    velvet(b, &["add", "only on b"]);
    login_ok(b, &s2.url, &moved.email, &[], &[]);
    let shown = velvet(b, &["show"]);
    assert!(
        ["from a", "later on a", "only on b"]
            .iter()
            .all(|t| shown.contains(t)),
        "{shown}"
    );
    assert_eq!(saved_server(b), s2.url);
    velvet(b, &["sync"]);
}

#[test]
fn login_upload_refuses_has_data() {
    let Some(s) = spawn_velvet_server() else {
        return;
    };
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let (a, b) = (a.path(), b.path());
    let acct = block_on(Account::new(&s));
    velvet(a, &["add", "from a"]);
    login_ok(a, &s.url, &acct.email, &[""], &[]);
    let raw = std::fs::read_to_string(a.join("encryption.key")).unwrap();
    velvet(b, &["add", "only on b"]);
    let out = login(b, &s.url, &acct.email, &[raw.trim()], &["--upload"]);
    assert_eq!(out.code, 1, "{}", out.all());
    assert!(
        out.stderr
            .contains("This server already has your account's tasks"),
        "{}",
        out.all()
    );
    assert!(!b.join("session.token").exists());
    assert!(velvet(b, &["show"]).contains("only on b"));
    velvet(a, &["sync"]);
    assert!(velvet(a, &["show"]).contains("from a"));
}

#[test]
fn sync_follows_a_move() {
    let Some(s) = spawn_velvet_server() else {
        return;
    };
    let old = redirect_server(&s.url);
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let (a, b) = (a.path(), b.path());
    let acct = block_on(Account::new(&s));
    velvet(a, &["add", "from a"]);
    login_ok(a, &s.url, &acct.email, &[""], &[]);
    let raw = std::fs::read_to_string(a.join("encryption.key")).unwrap();
    login_ok(b, &s.url, &acct.email, &[raw.trim()], &[]);
    // B still has the old address.
    std::fs::write(b.join("server.url"), format!("{old}\n\n")).unwrap();
    let out = run(b, &["sync"], "");
    assert_eq!(out.code, 0, "{}", out.all());
    assert!(
        out.stderr.contains(&format!(
            "Your server moved to {}. Velvet now syncs there.",
            host(&s.url)
        )),
        "{}",
        out.all()
    );
    assert_eq!(saved_server(b), s.url);
    assert!(velvet(b, &["show"]).contains("from a"));
}

/// An unreachable server answers the move check with "no move", but the sync
/// that follows fails, so the check isn't marked done: it asks again next time.
#[test]
fn sync_offline_does_not_mark_the_move_check_done() {
    let Some(s) = spawn_velvet_server() else {
        return;
    };
    let a = tempfile::tempdir().unwrap();
    let a = a.path();
    let acct = block_on(Account::new(&s));
    login_ok(a, &s.url, &acct.email, &[""], &[]);
    let dead = "http://127.0.0.1:1";
    std::fs::write(a.join("server.url"), format!("{dead}\n\n")).unwrap();
    let out = run(a, &["sync"], "");
    assert_eq!(out.code, 1, "{}", out.all());
    assert_eq!(saved_server(a), dead);
    let text = std::fs::read_to_string(a.join("server.url")).unwrap();
    assert_eq!(text.lines().nth(1).unwrap_or("").trim(), "", "{text:?}");
}

#[test]
fn bad_redirect_changes_nothing() {
    let (Some(s1), Some(s2)) = (spawn_velvet_server(), spawn_velvet_server()) else {
        return;
    };
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let (a, b) = (a.path(), b.path());
    let acct = block_on(Account::new(&s1));
    velvet(a, &["add", "from a"]);
    login_ok(a, &s1.url, &acct.email, &[""], &[]);
    let raw = std::fs::read_to_string(a.join("encryption.key")).unwrap();
    login_ok(b, &s1.url, &acct.email, &[raw.trim()], &[]);
    // Redirects to a server that doesn't hold this session.
    let old = redirect_server(&s2.url);
    std::fs::write(b.join("server.url"), format!("{old}\n\n")).unwrap();
    let out = run(b, &["sync"], "");
    assert!(!out.stderr.contains("moved"), "{}", out.all());
    assert_eq!(saved_server(b), old);
}

/// Velvet 0.3's commands and flags are gone.
#[test]
fn commands_from_03_are_gone() {
    let a = tempfile::tempdir().unwrap();
    for cmd in ["key-url", "key-generate", "key-set", "key-info"] {
        let err = fail(a.path(), &[cmd, "x"]);
        assert!(err.contains("unrecognized subcommand"), "{cmd}: {err}");
    }
    let err = fail(a.path(), &["sync", "--key", "x"]);
    assert!(err.contains("unexpected argument"), "{err}");
}

/// After an upload that failed the device still syncs its old server, and
/// signing in to the new one goes on with it, asking nothing.
#[test]
fn a_failed_upload_goes_on() {
    use velvet_core::test_support::{Fault, fault_proxy};
    for (fault, flag) in [
        (Fault::Refuse, &["--upload"][..]),
        (Fault::LoseReply, &["--upload"]),
        (Fault::LoseReply, &[]),
    ] {
        let Some(s1) = spawn_velvet_server() else {
            return;
        };
        let a = tempfile::tempdir().unwrap();
        let a = a.path();
        velvet(a, &["add", "from a"]);
        let acct = account(&s1);
        let (s2, moved) = moved_to(&acct, &s1);
        let proxy = fault_proxy(&s2.url);
        login_ok(a, &s1.url, &acct.email, &[&acct.key.to_words()], &[]);
        proxy.fail("add-version", fault);
        let out = login(a, &proxy.url, &moved.email, &[], &["--upload"]);
        assert_eq!(out.code, 1, "{}", out.all());
        assert_eq!(saved_server(a), s1.url, "a failed sign-in saves nothing");

        velvet(a, &["add", "since"]);
        assert!(velvet(a, &["sync"]).contains("synced (changes sent)"));
        assert_eq!(saved_server(a), s1.url);

        proxy.heal();
        login_ok(a, &proxy.url, &moved.email, &[], flag);
        assert_has(&proxy.url, &moved, &["from a", "since"]);
    }
}

/// The process is killed while the server takes its upload.
#[test]
fn an_upload_killed_halfway_goes_on() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    use std::sync::{Arc, Mutex};
    use velvet_core::test_support::{TEST_PASSWORD, fault_proxy};
    let Some(srv) = spawn_velvet_server() else {
        return;
    };
    let a = tempfile::tempdir().unwrap();
    let a = a.path();
    velvet(a, &["add", "from a"]);
    let acct = account(&srv);
    let words = acct.key.to_words();
    let proxy = fault_proxy(&srv.url);
    let login = ["login", "--server", &proxy.url, "--email", &acct.email];
    let mut cmd = Command::new(assert_cmd::cargo::cargo_bin("velvet"));
    for v in common::ENV {
        cmd.env_remove(v);
    }
    cmd.arg("--data").arg(a).args(login);
    cmd.stdin(Stdio::piped()).stdout(Stdio::null());
    let child = Arc::new(Mutex::new(cmd.stderr(Stdio::null()).spawn().unwrap()));
    let victim = child.clone();
    // The request still goes on to the server.
    proxy.before("add-version", move || {
        let mut child = victim.lock().unwrap();
        child.kill().unwrap();
        child.wait().unwrap();
    });
    let mut stdin = child.lock().unwrap().stdin.take().unwrap();
    write!(stdin, "{TEST_PASSWORD}\n{words}\n").unwrap();
    drop(stdin);
    let ended = loop {
        if let Some(status) = child.lock().unwrap().try_wait().unwrap() {
            break status;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    assert!(!ended.success());
    assert!(!a.join("session.token").exists());

    velvet(a, &["add", "since"]);
    login_ok(a, &proxy.url, &acct.email, &[&words], &[]);
    assert_has(&proxy.url, &acct, &["from a", "since"]);
}

/// A new device finds these tasks in the account.
fn assert_has(server: &str, acct: &Account, titles: &[&str]) {
    let b = tempfile::tempdir().unwrap();
    login_ok(b.path(), server, &acct.email, &[&acct.key.to_words()], &[]);
    let shown = velvet(b.path(), &["show"]);
    for t in titles {
        assert_eq!(shown.matches(t).count(), 1, "{t}: {shown}");
    }
}

/// The plain line of the task called `title` in `shown`, without its id.
fn line_of(shown: &str, title: &str) -> String {
    let line = shown.lines().find(|l| l.contains(title));
    let line = line.unwrap_or_else(|| panic!("no {title} in {shown}"));
    line.trim_start()[9..].to_string()
}

/// Imports open tasks (title, priority, tag) as Taskwarrior exports them: a
/// priority and tags that Velvet itself doesn't set.
fn import_from_taskwarrior(data: &Path, tasks: &[(&str, &str, &str)]) {
    let tasks: Vec<_> = tasks
        .iter()
        .map(|(title, priority, tag)| {
            serde_json::json!({
                "description": title,
                "status": "pending",
                "entry": "20231114T221320Z",
                "uuid": uuid::Uuid::new_v4(),
                "priority": priority,
                "tags": [tag],
            })
        })
        .collect();
    let f = data.join("tw.json");
    std::fs::write(&f, serde_json::to_string(&tasks).unwrap()).unwrap();
    velvet(data, &["import-taskwarrior", f.to_str().unwrap(), "--yes"]);
}

#[test]
fn tags_are_added_removed_and_shown() {
    let a = tempfile::tempdir().unwrap();
    let a = a.path();
    let args = ["add", "Call", "--tag", "phone", "--tag", "#errand"];
    let id = velvet(a, &args);
    let id = id.trim();
    let tags = || json(a, &["show"])["open"][0]["task"]["tags"].clone();
    assert_eq!(tags(), serde_json::json!(["errand", "phone"]));

    let edit = ["edit", id, "--tag", "home", "--tag", "#work"];
    velvet(
        a,
        &[&edit[..], &["--no-tag", "#phone", "--no-tag", "errand"]].concat(),
    );
    assert_eq!(tags(), serde_json::json!(["home", "work"]));
    // A tag that isn't on the task is left alone; so are the others.
    velvet(
        a,
        &["edit", id, "--no-tag", "garden", "--title", "Call Ann"],
    );
    assert_eq!(tags(), serde_json::json!(["home", "work"]));

    let both = fail(a, &["edit", id, "--tag", "home", "--no-tag", "#home"]);
    assert!(both.contains("both --tag and --no-tag"), "{both}");
    let spaces = fail(a, &["add", "x", "--tag", "two words"]);
    assert!(spaces.contains("a tag can't have spaces"), "{spaces}");
    assert!(fail(a, &["edit", id, "--tag", "starred"]).contains("the star"));
    assert_eq!(tags(), serde_json::json!(["home", "work"]));

    // Tags from Taskwarrior can break Velvet's rules, and can be removed.
    import_from_taskwarrior(a, &[("Odd", "H", "#odd")]);
    let odd = json(a, &["search", "odd"])["groups"][0]["open"][0]["task"].clone();
    assert_eq!(odd["tags"], serde_json::json!(["#odd"]));
    velvet(
        a,
        &["edit", odd["id"].as_str().unwrap(), "--no-tag", "#odd"],
    );
    let odd = json(a, &["search", "odd"])["groups"][0]["open"][0]["task"].clone();
    assert_eq!(odd["tags"], serde_json::json!([]));
}

#[test]
fn plain_output_shows_priority_and_tags() {
    let a = tempfile::tempdir().unwrap();
    let a = a.path();
    let all = ["--date", "2020-01-01", "--deadline", "2020-01-02", "--star"];
    let tags = ["--priority", "H", "--tag", "phone", "--tag", "errand"];
    velvet(a, &[&["add", "Full"], &all[..], &tags].concat());
    velvet(a, &["add", "Medium one", "--priority", "M"]);
    velvet(a, &["add", "Low one", "--priority", "L"]);
    velvet(a, &["add", "Plain"]);
    import_from_taskwarrior(a, &[("Own", "later", "next")]);

    let shown = velvet(a, &["show"]);
    let full = "[ ] Full [High] (2020-01-01) [due 2020-01-02] #errand #phone \u{2605}";
    assert_eq!(line_of(&shown, "Full"), full);
    assert_eq!(line_of(&shown, "Medium one"), "[ ] Medium one [Medium]");
    assert_eq!(line_of(&shown, "Low one"), "[ ] Low one [Low]");
    assert_eq!(line_of(&shown, "Plain"), "[ ] Plain");
    assert_eq!(line_of(&shown, "Own"), "[ ] Own [later] #next");
    assert_eq!(line_of(&velvet(a, &["starred"]), "Full"), full);
    assert_eq!(line_of(&velvet(a, &["search", "full"]), "Full"), full);
    assert_eq!(
        line_of(&velvet(a, &["agenda"]), "Full"),
        "[ ] 2020-01-01 Full [High] [due 2020-01-02] #errand #phone \u{2605} (My Tasks)"
    );
}

#[test]
fn search_filters_by_priority_and_tag() {
    let a = tempfile::tempdir().unwrap();
    let a = a.path();
    velvet(a, &["add", "Call Ann", "--priority", "H", "--tag", "phone"]);
    velvet(a, &["add", "Call Bob", "--priority", "L", "--tag", "Phone"]);
    velvet(a, &["add", "Shop", "--priority", "H", "--tag", "errand"]);
    velvet(a, &["add", "Rest"]);
    import_from_taskwarrior(a, &[("Own", "later", "next")]);
    let found = |args: &[&str]| -> Vec<String> {
        let r = json(a, &[&["search"], args].concat());
        let mut titles: Vec<String> = r["groups"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|g| g["open"].as_array().unwrap())
            .map(|h| h["task"]["title"].as_str().unwrap().to_string())
            .collect();
        titles.sort();
        titles
    };

    // Any of the values of one filter; both filters, and the text, together.
    assert_eq!(found(&["--priority", "H"]), ["Call Ann", "Shop"]);
    assert_eq!(
        found(&["--priority", "L", "--priority", "none"]),
        ["Call Bob", "Rest"]
    );
    assert_eq!(found(&["--priority", "later"]), ["Own"]);
    assert_eq!(
        found(&["--tag", "#phone", "--tag", "errand"]),
        ["Call Ann", "Shop"]
    );
    assert_eq!(found(&["--priority", "H", "--tag", "phone"]), ["Call Ann"]);
    assert_eq!(found(&["call", "--priority", "H"]), ["Call Ann"]);
    assert_eq!(found(&["--tag", "Phone", "call"]), ["Call Bob"]);
    assert!(found(&["--tag", "garden"]).is_empty());

    let out = run(a, &["search", "--all"], "");
    assert_ne!(out.code, 0, "{}", out.all());
}

#[test]
fn tags_are_listed_renamed_merged_and_deleted() {
    let a = tempfile::tempdir().unwrap();
    let a = a.path();
    assert_eq!(velvet(a, &["tags"]), "No tags\n");
    assert_eq!(json(a, &["tags"]), serde_json::json!([]));
    velvet(a, &["add", "Shop", "--tag", "errand", "--tag", "town"]);
    let old = velvet(a, &["add", "Post", "--tag", "errand"]);
    velvet(a, &["done", old.trim()]);
    let listed = "#errand (1 open, 2 total)\n#town (1 open, 1 total)\n";
    assert_eq!(velvet(a, &["tags"]), listed);
    assert_eq!(
        json(a, &["tags"])[0],
        serde_json::json!({"name": "errand", "open_count": 1, "total_count": 2})
    );

    let renamed = json(a, &["tags", "rename", "#errand", "#shopping"]);
    assert_eq!(renamed["Count"], 2);
    let listed = "#shopping (1 open, 2 total)\n#town (1 open, 1 total)\n";
    assert_eq!(velvet(a, &["tags"]), listed);

    let exists = fail(a, &["tags", "rename", "town", "shopping"]);
    assert!(
        exists.contains("already exists") && exists.contains("--merge"),
        "{exists}"
    );
    assert_eq!(velvet(a, &["tags"]), listed);
    velvet(a, &["tags", "rename", "town", "shopping", "--merge"]);
    assert_eq!(velvet(a, &["tags"]), "#shopping (1 open, 2 total)\n");

    assert!(fail(a, &["tags", "rename", "shopping", "a b"]).contains("spaces"));
    assert!(fail(a, &["tags", "rename", "town", "x"]).contains("not found"));
    assert!(fail(a, &["tags", "delete", "town"]).contains("not found"));
    velvet(a, &["tags", "delete", "#shopping"]);
    assert_eq!(velvet(a, &["tags"]), "No tags\n");
    assert_eq!(json(a, &["show"])["open"][0]["task"]["title"], "Shop");
    velvet(a, &["undo"]);
    assert_eq!(velvet(a, &["tags"]), "#shopping (1 open, 2 total)\n");
}

#[test]
fn lists_and_starred_sort_by_priority() {
    let a = tempfile::tempdir().unwrap();
    let a = a.path();
    velvet(a, &["list-create", "Work"]);
    velvet(a, &["add", "none", "--list", "Work", "--star"]);
    let high = ["add", "urgent", "--list", "Work", "--star"];
    velvet(a, &[&high[..], &["--priority", "H"]].concat());
    velvet(a, &["add", "small", "--list", "Work", "--priority", "L"]);

    velvet(a, &["sort", "Work", "priority"]);
    let shown = velvet(a, &["show", "Work"]);
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(
        [lines[0], lines[2], lines[4]],
        ["High", "Low", "No priority"],
        "{shown}"
    );
    assert_eq!(json(a, &["show", "Work"])["list"]["sort"], "Priority");

    velvet(a, &["sort", "--starred", "priority"]);
    let shown = velvet(a, &["starred"]);
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!([lines[0], lines[2]], ["High", "No priority"], "{shown}");
    assert!(fail(a, &["sort", "Work", "sideways"]).contains("priority"));
}
