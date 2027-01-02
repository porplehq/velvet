//! Tests of [`crate::import`], through its Microsoft To Do source.

use crate::error::VelvetError;
use crate::import::*;
use crate::keys::VELVET_NAMESPACE;
use crate::model::*;
use crate::store::Store;
use crate::test_support::mem_store;
use crate::views;
use chrono::{DateTime, NaiveDate, Utc};
use taskchampion::storage::inmemory::InMemoryStorage;
use uuid::Uuid;

const SMALL: &str = include_str!("../tests/fixtures/microsoft_todo_small.json");
const TZ: chrono_tz::Tz = chrono_tz::UTC;
const OPEN: ImportOptions = ImportOptions { completed: false };
const ALL: ImportOptions = ImportOptions { completed: true };

type Mem = Store<InMemoryStorage>;

/// Written out: a change of the ids would double everyone's tasks.
fn id(name: &str) -> TaskId {
    TaskId(Uuid::new_v5(
        &VELVET_NAMESPACE,
        format!("microsoft:{name}").as_bytes(),
    ))
}

async fn import(s: &mut Mem, data: &str, options: ImportOptions) -> ImportSummary {
    let source = ImportSource::MicrosoftToDo;
    let ops = s.num_local_operations().await.unwrap();
    let before = s.index().clone();
    let preview = s.import_tasks(source, data, options, false).await.unwrap();
    assert_eq!(*s.index(), before, "a preview changes nothing");
    assert_eq!(s.num_local_operations().await.unwrap(), ops);
    let done = s.import_tasks(source, data, options, true).await.unwrap();
    assert_eq!(preview, done, "the preview says what the import does");
    done
}

fn get<'a>(s: &'a Mem, name: &str) -> &'a TaskRecord {
    s.index().task(id(name)).unwrap()
}

fn at(s: &str) -> Option<DateTime<Utc>> {
    Some(s.parse().unwrap())
}

fn day(s: &str) -> NaiveDate {
    s.parse().unwrap()
}

fn named(name: &str) -> ListKey {
    ListKey::Named(name.into())
}

fn list_names(s: &Mem) -> Vec<String> {
    let (today, now) = (crate::test_support::today(), crate::test_support::now());
    let lists = views::lists(s.index(), today, now);
    lists.into_iter().map(|l| l.name).collect()
}

/// The open titles of a list as it shows, subtasks after a `/`.
fn titles(s: &Mem, list: &ListKey) -> Vec<String> {
    let (today, now) = (crate::test_support::today(), crate::test_support::now());
    let view = views::list_view(s.index(), list, today, now).unwrap();
    let mut out = Vec::new();
    for node in view.open {
        out.push(node.task.title);
        out.extend(node.subtasks.iter().map(|t| format!("/{}", t.title)));
    }
    out
}

fn note(kind: ImportNoteKind, items: &[&str]) -> ImportNote {
    let items = items.iter().map(|s| s.to_string()).collect();
    ImportNote { kind, items }
}

/// One list, "Work", with these tasks.
fn work(tasks: &str) -> String {
    format!(r#"{{"lists":[{{"id":"w","displayName":"Work","tasks":[{tasks}]}}]}}"#)
}

#[tokio::test]
async fn fields_and_report() {
    use ImportNoteKind as K;
    let mut s = mem_store(TZ).await;
    let r = import(&mut s, SMALL, OPEN).await;
    assert_eq!(
        r,
        ImportSummary {
            tasks: 6,
            lists: 2,
            lists_created: 2,
            already_present: 0,
            // "Hall", and "Buy stamps" with its two steps.
            completed_left_out: 4,
            notes: vec![
                note(K::Repeat, &["Thanksgiving"]),
                note(K::Reminder, &["Bins out"]),
                note(K::Status, &["Call the plumber"]),
                note(K::SubtasksInDetails, &["Bins out"]),
                note(K::Attachments, &["Call the plumber"]),
                note(K::Links, &["Call the plumber"]),
                note(K::Tags, &["a,b"]),
                note(K::SharedLists, &["Home"]),
                note(K::UnknownFields, &["somethingNew"]),
            ],
        }
    );
    assert_eq!(list_names(&s), ["My Tasks", "Home", "Someday"]);

    let t = get(&s, "plain");
    assert_eq!(t.details, "Use the blue can.\nTwice a week.");
    assert_eq!((&t.list, t.when.as_ref()), (&ListKey::MyTasks, None));
    assert_eq!(t.priority.as_deref(), Some("L"));
    assert_eq!(t.tags, ["Errand", "Red-category"]);
    assert_eq!(t.entry, at("2026-06-01T11:15:19Z"));
    assert_eq!(t.starred_at, None);

    let t = get(&s, "star");
    assert_eq!(t.when, at("2026-07-08T16:30:00Z").map(When::At));
    assert_eq!(t.deadline, Some(day("2026-07-10")));
    assert!(t.starred_at.is_some());
    assert_eq!(t.priority, None, "a star isn't a high priority");

    let t = get(&s, "weekly");
    assert_eq!(t.list, named("Home"));
    assert_eq!(t.when, Some(When::AllDay(day("2026-07-06"))));
    assert_eq!(t.iter.as_deref(), Some("FREQ=WEEKLY;INTERVAL=1;BYDAY=MO"));
    assert_eq!(t.details, "Both bins\n\n- [x] Paper\n- [ ] Glass");
    let t = get(&s, "yearly");
    assert_eq!((t.iter.as_ref(), t.deadline), (None, None));
    assert_eq!(t.when, Some(When::AllDay(day("2026-11-26"))));

    // The newest on top, the steps in their order.
    let shown = titles(&s, &ListKey::MyTasks);
    let want = [
        "Call the plumber",
        "Water the ferns",
        "/Kitchen",
        "/Bedroom",
    ];
    assert_eq!(shown, want);
    assert_eq!(titles(&s, &named("Home")), ["Bins out", "Thanksgiving"]);
}

#[tokio::test]
async fn completed_tasks_come_with_the_switch() {
    let mut s = mem_store(TZ).await;
    import(&mut s, SMALL, OPEN).await;
    // Turning it on later adds what was left out.
    let r = import(&mut s, SMALL, ALL).await;
    assert_eq!((r.tasks, r.completed_left_out), (4, 0));
    let t = get(&s, "done");
    assert_eq!(t.status, TaskStatus::Completed);
    assert_eq!(t.completed_at, at("2026-05-03T00:00:00Z"));
    assert_eq!(t.iter, None);
    let found = get(&s, "done/s1");
    assert_eq!(found.completed_at, at("2026-05-02T09:00:00Z"));
    assert_eq!(found.completed_with, None);
    // An open step goes with its task, as when completing it here.
    let pay = get(&s, "done/s2");
    assert_eq!(pay.status, TaskStatus::Completed);
    assert_eq!(pay.completed_with, Some(id("done")));
    let hall = get(&s, "plain/s2");
    assert_eq!(hall.status, TaskStatus::Completed);
    assert_eq!(hall.parent, Some(id("plain")));

    s.uncomplete(id("done")).await.unwrap();
    assert_eq!(get(&s, "done/s2").status, TaskStatus::Open);
}

#[tokio::test]
async fn a_second_import_changes_nothing_that_is_here() {
    let mut s = mem_store(TZ).await;
    import(&mut s, SMALL, ALL).await;
    let titled = |t: &str| TaskPatch {
        title: Some(t.into()),
        ..Default::default()
    };
    s.update_task(id("star"), titled("Edited")).await.unwrap();
    s.complete(id("weekly")).await.unwrap();
    s.delete_task(id("plain")).await.unwrap();
    s.rename_list(&named("Home"), "House").await.unwrap();
    s.delete_list(&named("Someday")).await.unwrap();
    let before = s.index().clone();
    let ops = s.num_local_operations().await.unwrap();
    let r = import(&mut s, SMALL, ALL).await;
    assert_eq!((r.tasks, r.lists, r.lists_created), (0, 0, 0));
    // Every task and step in the file, "Bins out" with the two in its details.
    assert_eq!(r.already_present, 12);
    assert!(
        r.notes
            .iter()
            .all(|n| n.kind != ImportNoteKind::NewSubtasks)
    );
    assert_eq!(*s.index(), before);
    assert_eq!(s.num_local_operations().await.unwrap(), ops);

    // New ones find the renamed list, and go below what is there.
    let more = SMALL.replace(
        r#""id": "yearly", "title": "Thanksgiving""#,
        r#""id": "new", "title": "Paint", "createdDateTime": "2026-12-01T10:00:00Z"},
           {"id": "yearly", "title": "Thanksgiving""#,
    );
    let r = import(&mut s, &more, OPEN).await;
    assert_eq!((r.tasks, r.lists, r.lists_created), (1, 1, 0));
    assert_eq!(get(&s, "new").list, named("House"));
    let house = titles(&s, &named("House"));
    assert_eq!(house.last().unwrap(), "Paint", "{house:?}");
}

#[tokio::test]
async fn a_new_step_finds_its_task() {
    let task = |id: &str, steps: &str| {
        format!(r#"{{"id":"{id}","title":"{id}","checklistItems":[{steps}]}}"#)
    };
    let step = |id: &str| format!(r#"{{"id":"{id}","displayName":"{id}"}}"#);
    let ids = ["open", "moved", "completed", "deleted", "repeating"];
    let one: Vec<_> = ids.map(|i| task(i, &step("one"))).to_vec();
    let two: Vec<_> = ids
        .map(|i| task(i, &format!("{},{}", step("one"), step("two"))))
        .to_vec();
    let mut s = mem_store(TZ).await;
    import(&mut s, &work(&one.join(",")), OPEN).await;
    let to = MoveTo {
        list: ListKey::MyTasks,
        parent: None,
        after: None,
    };
    s.move_task(id("moved"), to).await.unwrap();
    s.complete(id("completed")).await.unwrap();
    s.delete_task(id("deleted")).await.unwrap();
    s.delete_task(id("repeating/one")).await.unwrap();
    let rule = RepeatRule::from_rrule("FREQ=DAILY", TZ).unwrap();
    let patch = TaskPatch {
        when: Some(Some(When::AllDay(day("2026-07-06")))),
        repeat: Some(Some(rule)),
        ..Default::default()
    };
    s.update_task(id("repeating"), patch).await.unwrap();

    let r = import(&mut s, &work(&two.join(",")), OPEN).await;
    assert_eq!((r.tasks, r.already_present), (3, 12));
    let left_out = note(ImportNoteKind::NewSubtasks, &["repeating"]);
    assert_eq!(r.notes, [left_out]);
    let place = |name: &str| (get(&s, name).list.clone(), get(&s, name).parent);
    assert_eq!(place("open/two"), (named("Work"), Some(id("open"))));
    assert_eq!(place("moved/two"), (ListKey::MyTasks, Some(id("moved"))));
    // A completed task can't take an open one.
    assert_eq!(place("completed/two"), (named("Work"), None));
    for gone in ["deleted/two", "repeating/two"] {
        assert!(s.index().task(id(gone)).is_none(), "{gone}");
    }
    let order = |name: &str| get(&s, name).order.clone().unwrap();
    assert!(order("open/one") < order("open/two"));
}

#[tokio::test]
async fn lists_that_are_here_keep_their_names() {
    let mut s = mem_store(TZ).await;
    s.rename_list(&ListKey::MyTasks, "Inbox").await.unwrap();
    s.create_list("home").await.unwrap();
    let mine = NewTask {
        list: ListKey::MyTasks,
        parent: None,
        title: "Mine".into(),
        details: String::new(),
        when: None,
        deadline: None,
        starred: false,
        repeat: None,
        nag: None,
        priority: None,
        tags: vec![],
    };
    s.add_task(mine).await.unwrap();
    import(&mut s, SMALL, OPEN).await;
    assert_eq!(list_names(&s), ["Inbox", "home", "Home (2)", "Someday"]);
    assert_eq!(titles(&s, &ListKey::MyTasks)[0], "Mine");

    // A deleted list comes back only for a new task.
    s.delete_list(&named("Someday")).await.unwrap();
    let more = SMALL.replace(
        r#""displayName": "Someday", "wellknownListName": "none", "tasks": []"#,
        r#""displayName": "Someday", "tasks": [{"id": "x", "title": "Sail"}]"#,
    );
    let r = import(&mut s, &more, OPEN).await;
    assert_eq!((r.tasks, r.lists_created), (1, 1));
    assert_eq!(titles(&s, &named("Someday")), ["Sail"]);
}

#[tokio::test]
async fn what_cannot_be_read_is_noted_or_refused() {
    use ImportNoteKind as K;
    let mut s = mem_store(TZ).await;
    let before = s.index().clone();
    for bad in [
        "",
        "nope",
        "{}",
        "[]",
        r#"{"items":[]}"#,
        r#"{"lists":[{"displayName":"no id"}]}"#,
        r#"{"lists":[{"id":"a","tasks":[{"id":"fine"},{"title":"no id"}]}]}"#,
        r#"{"lists":[{"id":"a","tasks":[{"id":"fine"},{"id":"b","title":5}]}]}"#,
    ] {
        let source = ImportSource::MicrosoftToDo;
        let err = s.import_tasks(source, bad, OPEN, true).await.unwrap_err();
        assert!(
            matches!(err, VelvetError::InvalidInput(_)),
            "{bad}: {err:?}"
        );
    }
    assert_eq!(*s.index(), before);

    let odd = work(
        r#"{"id":"a","title":" two\nlines ","status":null,"createdDateTime":"never",
            "dueDateTime":{"dateTime":"soon","timeZone":"UTC"}},
           {"id":"a","title":"the same again"},
           {"id":"b","isReminderOn":true,"startDateTime":{"dateTime":"2026-07-01T00:00:00","timeZone":"UTC"},
            "dueDateTime":{"dateTime":"2026-07-02T00:00:00","timeZone":"UTC"},
            "reminderDateTime":{"dateTime":"2026-07-01T09:00:00","timeZone":"Made Up Time"}},
           {"id":"c","title":"off","isReminderOn":false,
            "reminderDateTime":{"dateTime":"2026-07-01T09:00:00","timeZone":"UTC"}}"#,
    );
    let r = import(&mut s, &format!("\u{feff}{odd}"), OPEN).await;
    assert_eq!((r.tasks, r.already_present), (3, 1));
    let notes = [
        note(K::Date, &["two lines"]),
        note(K::Reminder, &["(untitled)"]),
        note(K::StartDate, &["(untitled)"]),
    ];
    assert_eq!(r.notes, notes);
    assert_eq!(get(&s, "a").title, "two lines");
    assert_eq!(get(&s, "b").when, Some(When::AllDay(day("2026-07-02"))));
    assert_eq!(get(&s, "c").when, None);
}

#[tokio::test]
async fn an_import_is_one_undo_step() {
    let mut s = mem_store(TZ).await;
    let before = s.index().clone();
    import(&mut s, SMALL, ALL).await;
    assert!(s.undo().await.unwrap());
    assert_eq!(*s.index(), before);
    assert_eq!(import(&mut s, SMALL, ALL).await.tasks, 10);
}

/// The next occurrence follows the rule, from the due date.
#[tokio::test]
async fn an_imported_repeat_goes_on() {
    let mut s = mem_store(TZ).await;
    import(&mut s, SMALL, OPEN).await;
    let next = s.complete(id("weekly")).await.unwrap().unwrap();
    let Some(When::AllDay(next)) = s.index().task(next).unwrap().when else {
        panic!("a day");
    };
    assert_eq!(chrono::Datelike::weekday(&next), chrono::Weekday::Mon);
}

#[tokio::test]
async fn an_imported_29_february_is_on_the_28th_in_other_years() {
    let pattern = r#""type": "relativeYearly", "interval": 1, "month": 11, "daysOfWeek": ["thursday"], "index": "fourth""#;
    let leap = r#""type": "absoluteYearly", "interval": 1, "month": 2, "dayOfMonth": 29"#;
    let data = SMALL
        .replace(pattern, leap)
        .replace("2026-11-26", "2096-02-29");
    let mut s = mem_store(TZ).await;
    import(&mut s, &data, OPEN).await;
    let next = s.complete(id("yearly")).await.unwrap().unwrap();
    let when = s.index().task(next).unwrap().when.clone();
    assert_eq!(when, Some(When::AllDay(day("2097-02-28"))));
}

/// Subtasks at any depth end up under the top task, in order.
#[test]
fn subtasks_flatten_in_order() {
    let task = |id: &str, subtasks| ImportTask {
        id: id.into(),
        subtasks,
        ..Default::default()
    };
    let deep = task("b", vec![task("c", vec![task("d", vec![])])]);
    let top = task("a", vec![deep, task("e", vec![])]);
    let ids: Vec<_> = top.all_subtasks().iter().map(|t| t.id.clone()).collect();
    assert_eq!(ids, ["b", "c", "d", "e"]);
}

#[test]
fn spread_keys_go_up_and_stay_short() {
    for after in [None, Some("n"), Some("zz")] {
        let keys = spread_keys(5000, after);
        assert!(keys.is_sorted_by(|a, b| a < b), "{after:?}");
        assert!(after.is_none_or(|a| a < keys[0].as_str()));
        assert!(keys.iter().all(|k| k.len() < 12), "{after:?}");
    }
}

#[tokio::test]
async fn a_list_twice_in_the_file_is_one_list() {
    let mut s = mem_store(TZ).await;
    let list = |task: &str| {
        format!(r#"{{"id":"w","displayName":"Work","tasks":[{{"id":"{task}","title":"{task}"}}]}}"#)
    };
    let data = format!(r#"{{"lists":[{},{}]}}"#, list("a"), list("b"));
    let r = import(&mut s, &data, OPEN).await;
    assert_eq!((r.tasks, r.lists, r.lists_created), (2, 1, 1));
    assert_eq!(list_names(&s), ["My Tasks", "Work"]);
    assert_eq!(titles(&s, &named("Work")).len(), 2);
}

/// After 180 days only its id and status are left of a deleted list.
#[tokio::test]
async fn a_list_deleted_long_ago_stays_away_until_it_has_a_new_task() {
    use taskchampion::Operation;
    let mut s = mem_store(TZ).await;
    let empty = work("");
    import(&mut s, &empty, OPEN).await;
    s.delete_list(&named("Work")).await.unwrap();
    let uuid = Uuid::new_v5(&VELVET_NAMESPACE, b"microsoft-list:w");
    let data = s.load_data(uuid).await.unwrap().unwrap();
    let mut ops = s.begin();
    for (k, v) in data.iter().filter(|(k, _)| *k != "status") {
        ops.push(Operation::Update {
            uuid,
            property: k.clone(),
            old_value: Some(v.clone()),
            value: None,
            timestamp: Utc::now(),
        });
    }
    s.commit(ops).await.unwrap();
    assert_eq!(import(&mut s, &empty, OPEN).await.lists_created, 0);
    let r = import(&mut s, &work(r#"{"id":"n","title":"New"}"#), OPEN).await;
    assert_eq!((r.tasks, r.lists_created), (1, 1));
    assert_eq!(titles(&s, &named("Work")), ["New"]);
}

#[tokio::test]
async fn a_new_step_is_noted_even_if_its_title_is_part_of_the_details() {
    let task = |steps: &str| {
        work(&format!(
            r#"{{"id":"r","title":"Rent","body":{{"content":"Call a plumber"}},
                "dueDateTime":{{"dateTime":"2026-07-06T00:00:00","timeZone":"UTC"}},
                "recurrence":{{"pattern":{{"type":"daily","interval":1}}}},"checklistItems":[{steps}]}}"#
        ))
    };
    let mut s = mem_store(TZ).await;
    let one = r#"{"id":"1","displayName":"Pay"}"#;
    import(&mut s, &task(one), OPEN).await;
    assert!(import(&mut s, &task(one), OPEN).await.notes.is_empty());
    let two = format!(r#"{one},{{"id":"2","displayName":"plumber"}}"#);
    let r = import(&mut s, &task(&two), OPEN).await;
    assert_eq!(r.notes, [note(ImportNoteKind::NewSubtasks, &["Rent"])]);
}

/// Made to be slow: each took time by the square of its length.
#[tokio::test]
async fn a_hostile_file_takes_no_longer_than_its_size() {
    const N: usize = 300_000;
    let html = |body: String| {
        let body = serde_json::json!({"content": body, "contentType": "html"});
        work(&format!(r#"{{"id":"a","body":{body}}}"#))
    };
    let many = |f: &dyn Fn(usize) -> String| (0..N / 10).map(f).collect::<Vec<_>>().join(",");
    let files = [
        html("<a".repeat(N)),
        html("<".repeat(N)),
        html("&".repeat(N)),
        html("<title></title>".repeat(N / 5)),
        work(&format!(
            r#"{{"id":"a",{}}}"#,
            many(&|i| format!(r#""x{i}":1"#))
        )),
        work(&format!(
            r#"{{"id":"a","categories":[{}]}}"#,
            many(&|i| format!(r#""{i}""#))
        )),
        work(&format!(
            r#"{{"id":"a","categories":[{}]}}"#,
            many(&|i| format!(r#""t{i}""#))
        )),
        format!(
            r#"{{"lists":[{}]}}"#,
            many(&|i| format!(r#"{{"id":"{i}","displayName":"L"}}"#))
        ),
    ];
    for (i, file) in files.iter().enumerate() {
        let mut s = mem_store(TZ).await;
        let start = std::time::Instant::now();
        let source = ImportSource::MicrosoftToDo;
        s.import_tasks(source, file, OPEN, false).await.unwrap();
        // Seconds in a debug build; the slow way took minutes.
        let took = start.elapsed();
        assert!(took.as_secs() < 20, "file {i}: {took:?}");
    }
}
