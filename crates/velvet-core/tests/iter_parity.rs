//! Parity of `velvet_core::iter` with TaskChampion's own iterative scheduling.
//!
//! TaskChampion computes the next occurrence in the process's local zone
//! (`chrono::Local`), so this sets `TZ=America/New_York` at the start of `main`,
//! before any chrono call, and compares its successor tasks with
//! `iter::next_anchor` / `iter::shift_date` for the same zone. Linux only (TZ is
//! honoured by `chrono::Local` there); elsewhere it does nothing.

#[cfg(not(unix))]
fn main() {
    println!("iter_parity runs on unix only");
}

#[cfg(unix)]
fn main() {
    // SAFETY: first statement of a single-threaded harness; nothing else reads
    // the environment yet.
    unsafe { std::env::set_var("TZ", "America/New_York") };
    unix::run();
}

#[cfg(unix)]
mod unix {
    use chrono::{DateTime, Duration, TimeZone, Utc};
    use chrono_tz::America::New_York;
    use std::collections::HashMap;
    use taskchampion::storage::inmemory::InMemoryStorage;
    use taskchampion::{Operations, Replica, Status, Uuid, utc_timestamp};
    use velvet_core::iter::{IterType, next_anchor, shift_date};
    use velvet_core::keys::ITERATIVE_NAMESPACE;
    use velvet_core::successor::complete_iterative;

    struct Case {
        name: &'static str,
        iter: &'static str,
        iter_type: &'static str,
        iter_count: Option<u32>,
        due: Option<DateTime<Utc>>,
        scheduled: Option<DateTime<Utc>>,
        wait: Option<DateTime<Utc>>,
    }

    fn secs(t: DateTime<Utc>) -> DateTime<Utc> {
        utc_timestamp(t.timestamp())
    }

    fn ny(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
        New_York
            .with_ymd_and_hms(y, mo, d, h, mi, 0)
            .unwrap()
            .to_utc()
    }

    fn case(name: &'static str, iter: &'static str, iter_type: &'static str) -> Case {
        Case {
            name,
            iter,
            iter_type,
            iter_count: None,
            due: None,
            scheduled: None,
            wait: None,
        }
    }

    fn cases() -> Vec<Case> {
        let now = secs(Utc::now());
        let mut v = Vec::new();
        let mut add = |mut c: Case, due: DateTime<Utc>| {
            c.due = Some(due);
            v.push(c);
        };
        add(
            case(
                "fixed_plus_skips_missed",
                "FREQ=WEEKLY;BYDAY=MO,WE",
                "fixed+",
            ),
            now - Duration::days(7),
        );
        add(
            case(
                "fixed_plus_skips_missed_ny_midnight",
                "FREQ=WEEKLY;BYDAY=MO,WE",
                "fixed+",
            ),
            now - Duration::days(20),
        );
        add(
            case("fixed_plus_completed_early", "FREQ=DAILY", "fixed+"),
            now + Duration::minutes(30),
        );
        add(
            case("fixed_plus_same_day_later_time", "FREQ=DAILY", "fixed+"),
            now - Duration::days(2),
        );
        add(
            case("fixed_overdue", "daily", "fixed"),
            now - Duration::days(3),
        );
        add(
            case("fixed_weekly_overdue", "weekly", "fx"),
            now - Duration::days(24),
        );
        add(
            case("fixed_plus_weekly_overdue", "weekly", "fp"),
            now - Duration::days(24),
        );
        add(
            case("nth_weekday", "FREQ=MONTHLY;BYDAY=2TU", "fixed"),
            now - Duration::days(40),
        );
        add(
            case(
                "last_of_28_to_31",
                "FREQ=MONTHLY;BYMONTHDAY=28,29,30,31;BYSETPOS=-1",
                "fixed",
            ),
            ny(2027, 1, 31, 9, 0),
        );
        add(
            case(
                "fixed_plus_last_of_28_to_31",
                "FREQ=MONTHLY;BYMONTHDAY=28,29,30,31;BYSETPOS=-1",
                "fixed+",
            ),
            now - Duration::days(70),
        );
        add(
            case(
                "yearly_last_of_february",
                "FREQ=YEARLY;INTERVAL=1;BYMONTH=2;BYMONTHDAY=28,29;BYSETPOS=-1",
                "fixed",
            ),
            ny(2028, 2, 29, 9, 0),
        );
        add(
            case("fixed_plus_nth_weekday", "FREQ=MONTHLY;BYDAY=2TU", "f+"),
            now - Duration::days(70),
        );
        add(
            case("chained_weekly", "weekly", "chained"),
            now - Duration::days(24),
        );
        add(
            case("chained_byday", "FREQ=WEEKLY;BYDAY=MO,WE,FR", "ch"),
            now - Duration::days(3),
        );
        add(
            case("chained_weekdays", "weekdays", "chained"),
            now - Duration::days(1),
        );
        add(
            case("chained_daily", "daily", "chained"),
            now - Duration::hours(5),
        );
        add(
            case("chained_monthly", "monthly", "chained"),
            now - Duration::days(45),
        );
        add(
            case("chained_yearly", "yearly", "chained"),
            now - Duration::days(400),
        );
        add(
            case("chained_hourly", "PT3H", "chained"),
            now - Duration::days(1),
        );
        add(
            case("shorthand_p2w", "P2W", "fixed+"),
            now - Duration::days(30),
        );
        add(
            case("phrase_every_monday", "every monday", "fixed+"),
            now - Duration::days(30),
        );
        add(
            case(
                "phrase_every_two_weeks",
                "every two weeks on friday",
                "fixed",
            ),
            now - Duration::days(30),
        );
        // A fixed past anchor: the DST jump of 2026-03-08 in New York.
        add(
            case("dst_daily_fixed", "daily", "fixed"),
            ny(2026, 3, 7, 9, 0),
        );
        add(
            case("dst_weekly_fixed", "weekly", "fixed"),
            ny(2026, 3, 6, 12, 0),
        );
        add(
            case("dst_fall_back_daily", "daily", "fixed"),
            ny(2026, 10, 31, 9, 0),
        );
        add(
            case("dst_nonexistent_hour", "daily", "fixed"),
            ny(2026, 3, 7, 2, 30),
        );
        let mut c = case("dst_scheduled_wait_shift", "weekly", "fixed");
        c.scheduled = Some(ny(2026, 3, 3, 12, 0));
        c.wait = Some(ny(2026, 2, 24, 12, 0));
        add(c, ny(2026, 3, 6, 12, 0));
        let mut c = case("count_ends", "FREQ=DAILY;COUNT=3", "fixed");
        c.iter_count = Some(3);
        add(c, now - Duration::days(1));
        let mut c = case("count_continues", "FREQ=DAILY;COUNT=3", "fixed");
        c.iter_count = Some(2);
        add(c, now - Duration::days(1));
        add(
            case("until_passed", "FREQ=DAILY;UNTIL=20200101T000000Z", "fixed"),
            ny(2019, 12, 1, 9, 0),
        );
        add(
            case("until_ahead", "FREQ=DAILY;UNTIL=20991231T000000Z", "fixed"),
            now - Duration::days(1),
        );
        let mut c = case("scheduled_anchor", "weekly", "fixed+");
        c.scheduled = Some(now - Duration::days(10));
        c.wait = Some(now - Duration::days(12));
        v.push(c);
        let mut c = case("wait_anchor", "weekly", "fixed");
        c.wait = Some(now - Duration::days(10));
        v.push(c);
        v
    }

    async fn tc_successor(
        c: &Case,
    ) -> Option<(
        Option<DateTime<Utc>>,
        Option<DateTime<Utc>>,
        Option<DateTime<Utc>>,
        String,
    )> {
        let mut replica = Replica::new(InMemoryStorage::new());
        let mut ops = Operations::new();
        let uuid = Uuid::new_v4();
        let mut task = replica.create_task(uuid, &mut ops).await.unwrap();
        task.set_value("iter", Some(c.iter.to_string()), &mut ops)
            .unwrap();
        task.set_value("iter_type", Some(c.iter_type.to_string()), &mut ops)
            .unwrap();
        if let Some(n) = c.iter_count {
            task.set_value("iter_count", Some(n.to_string()), &mut ops)
                .unwrap();
        }
        task.set_due(c.due, &mut ops).unwrap();
        task.set_scheduled(c.scheduled, &mut ops).unwrap();
        task.set_wait(c.wait, &mut ops).unwrap();
        task.set_status(Status::Iterative, &mut ops).unwrap();
        task.done(&mut ops).unwrap();
        replica.commit_operations(ops).await.unwrap();
        let succ = replica
            .get_task(Uuid::new_v5(&ITERATIVE_NAMESPACE, uuid.as_bytes()))
            .await
            .unwrap()?;
        let count = succ.get_value("iter_count").unwrap_or("").to_string();
        Some((succ.get_due(), succ.get_scheduled(), succ.get_wait(), count))
    }

    /// A task with a full set of keys, for the whole-map comparison.
    struct FullCase {
        name: &'static str,
        iter: &'static str,
        iter_type: &'static str,
        iter_count: Option<u32>,
        due: DateTime<Utc>,
        until: Option<DateTime<Utc>>,
        extras: Vec<(String, String)>,
    }

    fn full_cases() -> Vec<FullCase> {
        let now = secs(Utc::now());
        let dep = Uuid::new_v4();
        let rich = || {
            vec![
                ("description".to_string(), "pay rent".to_string()),
                ("priority".to_string(), "H".to_string()),
                ("tag_x".to_string(), "".to_string()),
                ("project".to_string(), "home".to_string()),
                ("myuda".to_string(), "v".to_string()),
                ("velvet_details".to_string(), "some details".to_string()),
                ("annotation_1700000000".to_string(), "a note".to_string()),
                (format!("dep_{dep}"), "".to_string()),
                ("depends".to_string(), dep.to_string()),
                ("start".to_string(), "1700000100".to_string()),
                ("end".to_string(), "1700000200".to_string()),
                (
                    "scheduled".to_string(),
                    (now - Duration::days(9)).timestamp().to_string(),
                ),
                (
                    "wait".to_string(),
                    (now - Duration::days(10)).timestamp().to_string(),
                ),
            ]
        };
        let full = |name, iter, iter_type, count, due, until| FullCase {
            name,
            iter,
            iter_type,
            iter_count: count,
            due,
            until,
            extras: rich(),
        };
        vec![
            full(
                "full_fixed",
                "daily",
                "fixed",
                None,
                now - Duration::days(8),
                Some(now + Duration::days(30)),
            ),
            full(
                "full_fixed_plus",
                "weekly",
                "fixed+",
                Some(4),
                now - Duration::days(24),
                None,
            ),
            full(
                "full_chained",
                "FREQ=WEEKLY;BYDAY=MO,WE,FR",
                "chained",
                None,
                now - Duration::days(3),
                Some(now + Duration::days(4)),
            ),
            full(
                "full_dst_shift",
                "weekly",
                "fixed",
                None,
                ny(2026, 3, 6, 12, 0),
                Some(ny(2026, 3, 20, 12, 0)),
            ),
            full(
                "full_series_end",
                "FREQ=DAILY;COUNT=3",
                "fixed",
                Some(3),
                now - Duration::days(1),
                None,
            ),
            full(
                "full_until_passed",
                "FREQ=DAILY;UNTIL=20200101T000000Z",
                "fixed",
                None,
                ny(2019, 12, 1, 9, 0),
                None,
            ),
            // Velvet's day keys, agreeing with their dates: ours move them
            // (see `check_full`), the rest of the map must still match.
            FullCase {
                extras: vec![
                    ("description".to_string(), "day keys".to_string()),
                    (
                        "scheduled".to_string(),
                        ny(2026, 3, 4, 0, 0).timestamp().to_string(),
                    ),
                    ("velvet_allday".to_string(), "2026-03-04".to_string()),
                    ("velvet_deadline".to_string(), "2026-03-06".to_string()),
                ],
                ..full(
                    "full_velvet_day_keys",
                    "daily",
                    "fixed+",
                    None,
                    ny(2026, 3, 6, 23, 59) + Duration::seconds(59),
                    None,
                )
            },
            FullCase {
                extras: Vec::new(),
                ..full(
                    "full_bare",
                    "daily",
                    "fixed",
                    None,
                    now - Duration::days(2),
                    None,
                )
            },
        ]
    }

    /// Complete the task through TaskChampion; return its map before and after,
    /// the successor's map, and the clock bounds around the call.
    #[allow(deprecated)] // get_taskmap: the replacement returns TaskData, not the map
    async fn tc_full(
        c: &FullCase,
    ) -> (
        HashMap<String, String>,
        HashMap<String, String>,
        Option<HashMap<String, String>>,
        Uuid,
    ) {
        let mut replica = Replica::new(InMemoryStorage::new());
        let mut ops = Operations::new();
        let uuid = Uuid::new_v4();
        let mut task = replica.create_task(uuid, &mut ops).await.unwrap();
        task.set_value("iter", Some(c.iter.to_string()), &mut ops)
            .unwrap();
        task.set_value("iter_type", Some(c.iter_type.to_string()), &mut ops)
            .unwrap();
        if let Some(n) = c.iter_count {
            task.set_value("iter_count", Some(n.to_string()), &mut ops)
                .unwrap();
        }
        for (k, v) in &c.extras {
            task.set_value(k.as_str(), Some(v.clone()), &mut ops)
                .unwrap();
        }
        task.set_due(Some(c.due), &mut ops).unwrap();
        if let Some(u) = c.until {
            task.set_timestamp("until", Some(u), &mut ops).unwrap();
        }
        task.set_status(Status::Iterative, &mut ops).unwrap();
        let before = task.get_taskmap().clone();
        task.done(&mut ops).unwrap();
        let after = task.get_taskmap().clone();
        replica.commit_operations(ops).await.unwrap();
        let succ = replica
            .get_task(Uuid::new_v5(&ITERATIVE_NAMESPACE, uuid.as_bytes()))
            .await
            .unwrap()
            .map(|t| t.get_taskmap().clone());
        (before, after, succ, uuid)
    }

    /// Compare TaskChampion's successor map and the completed task's changes
    /// with `complete_iterative`'s. `entry` and `modified` are not compared;
    /// `end` may differ by the seconds the call took.
    ///
    /// Velvet's own day keys, `velvet_allday` and `velvet_deadline`, are not
    /// compared either: TaskChampion copies them unchanged, while Velvet moves
    /// them with the dates (they are Velvet's keys, so this is Velvet's call).
    /// Instead, each must name the local day of its date in the successor.
    fn check_full(rt: &tokio::runtime::Runtime, c: &FullCase) -> Result<(), String> {
        // TaskChampion reads its own clock: both must be in the same second.
        let (t0, (before, after, theirs, uuid), t1) = loop {
            let t0 = Utc::now();
            let done = rt.block_on(tc_full(c));
            let t1 = Utc::now();
            if t0.timestamp() == t1.timestamp() {
                break (t0, done, t1);
            }
        };
        let r = complete_iterative(&before, uuid, t0, New_York).map_err(|e| format!("{e}"))?;

        match (&theirs, &r.successor) {
            (None, None) => {}
            (Some(tc), Some((id, ours))) => {
                if *id != Uuid::new_v5(&ITERATIVE_NAMESPACE, uuid.as_bytes()) {
                    return Err(format!("successor id {id}"));
                }
                let strip = |m: &HashMap<String, String>| {
                    let mut m = m.clone();
                    m.remove("entry");
                    m.remove("modified");
                    m.remove("velvet_allday");
                    m.remove("velvet_deadline");
                    m
                };
                for (key, date) in [("velvet_allday", "scheduled"), ("velvet_deadline", "due")] {
                    let Some(day) = ours.get(key) else { continue };
                    let at: i64 = ours[date].parse().unwrap();
                    let local = utc_timestamp(at).with_timezone(&New_York).date_naive();
                    if *day != local.format("%Y-%m-%d").to_string() {
                        return Err(format!("{key} {day} is not the day of {date} ({local})"));
                    }
                }
                if strip(tc) != strip(ours) {
                    return Err(format!(
                        "successor maps differ\n  tc:    {:?}\n  ours:  {:?}",
                        sorted(&strip(tc)),
                        sorted(&strip(ours))
                    ));
                }
                let entry: i64 = ours["entry"].parse().unwrap();
                if entry < t0.timestamp() - 1 || entry > t1.timestamp() + 1 {
                    return Err(format!("entry {entry} not near now"));
                }
            }
            _ => {
                return Err(format!(
                    "successor presence: tc {} ours {}",
                    theirs.is_some(),
                    r.successor.is_some()
                ));
            }
        }

        // The completed task: apply our changes to its map and compare.
        let mut applied = before.clone();
        for (k, v) in &r.completed {
            match v {
                Some(v) => applied.insert(k.clone(), v.clone()),
                None => applied.remove(k),
            };
        }
        let mut tc_after = after.clone();
        applied.remove("modified");
        tc_after.remove("modified");
        let end_tc: i64 = tc_after
            .remove("end")
            .ok_or("tc set no end")?
            .parse()
            .unwrap();
        let end_ours: i64 = applied
            .remove("end")
            .ok_or("ours set no end")?
            .parse()
            .unwrap();
        if (end_tc - end_ours).abs() > 2 {
            return Err(format!("end differs: tc {end_tc} ours {end_ours}"));
        }
        if applied != tc_after {
            return Err(format!(
                "completed maps differ\n  tc:    {:?}\n  ours:  {:?}",
                sorted(&tc_after),
                sorted(&applied)
            ));
        }
        Ok(())
    }

    fn sorted(m: &HashMap<String, String>) -> Vec<(&String, &String)> {
        let mut v: Vec<_> = m.iter().collect();
        v.sort();
        v
    }

    pub fn run() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let mut failures = Vec::new();
        for c in cases() {
            // TaskChampion reads its own clock: both must be in the same second.
            let (now, theirs) = loop {
                let before = Utc::now();
                let theirs = rt.block_on(tc_successor(&c));
                if Utc::now().timestamp() == before.timestamp() {
                    break (before, theirs);
                }
            };
            let anchor = c.due.or(c.scheduled).or(c.wait).unwrap();
            let it = IterType::parse(c.iter_type).unwrap();
            let count = c.iter_count.unwrap_or(1);
            let next = next_anchor(c.iter, it, anchor, now, count, New_York).unwrap();
            let ours = next.map(|n| {
                let sh = |d: Option<DateTime<Utc>>| d.map(|d| shift_date(d, anchor, n, New_York));
                (
                    sh(c.due),
                    sh(c.scheduled),
                    sh(c.wait),
                    (count + 1).to_string(),
                )
            });
            if theirs == ours {
                println!(
                    "ok   {:<36} {:?}",
                    c.name,
                    ours.as_ref().map(|o| o.0.or(o.1).or(o.2))
                );
            } else {
                println!(
                    "FAIL {:<36}\n  taskchampion: {theirs:?}\n  velvet:       {ours:?}",
                    c.name
                );
                failures.push(c.name);
            }
        }
        for c in full_cases() {
            match check_full(&rt, &c) {
                Ok(()) => println!("ok   {:<36} (full map)", c.name),
                Err(e) => {
                    println!("FAIL {:<36}\n  {e}", c.name);
                    failures.push(c.name);
                }
            }
        }
        if !failures.is_empty() {
            eprintln!("parity failures: {failures:?}");
            std::process::exit(1);
        }
        println!("iter_parity: all cases match");
    }
}
