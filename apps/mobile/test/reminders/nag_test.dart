import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:timezone/data/latest.dart' as tzdata;
import 'package:timezone/timezone.dart' as tz;
import 'package:velvet/src/reminders/notifier.dart';
import 'package:velvet/src/reminders/reminder_scheduler.dart';
import 'package:velvet/src/rust/api/types.dart';
import 'package:velvet/src/state/settings.dart';

import '../support/fake_engine.dart';
import '../support/fake_reminders.dart';
import '../support/fakes.dart';
import '../support/pump_app.dart' show testNow;

final nowMs = testNow.millisecondsSinceEpoch;
const minute = 60000;

NagDto nag(String task, int start, {int every = 15, int? until, int? fireAt}) =>
    NagDto(
      task: task,
      title: 'T $task',
      fireAt: fireAt ?? start,
      start: start,
      every: every,
      until: until,
      allDay: false,
    );

DateTime at(int ms) => DateTime.fromMillisecondsSinceEpoch(ms, isUtc: true);

/// "Keep reminding" in the scheduler. Which tasks do is the core's rule.
void main() {
  late FakeEngineApi engine;
  late FakeNotifier notifier;
  late FakeClock clock;
  late AppSettings settings;

  setUp(() async {
    tzdata.initializeTimeZones();
    tz.setLocalLocation(tz.UTC);
    SharedPreferences.setMockInitialValues({});
    settings = await AppSettings.load();
    engine = FakeEngineApi();
    notifier = FakeNotifier();
    clock = FakeClock(testNow);
  });

  ReminderScheduler make() => ReminderScheduler(
    engine,
    settings,
    notifier,
    clock,
    policy: FakePolicy.byTime(),
  );

  test('armed_from_its_start_with_the_occurrence_in_the_payload', () async {
    // It waited until an hour ago, after its time.
    final start = nowMs - 60 * minute;
    final fireAt = start - 30 * minute;
    engine.nagsResult = [nag('pills', start, every: 5, fireAt: fireAt)];
    await make().replan();
    final r = notifier.repeating.single;
    expect(r.id, nagId('pills'));
    expect((r.title, r.payload), ('T pills', 'pills|$fireAt'));
    expect((r.start, r.every, r.exact), (at(start), 5, true));
    // The OS shows it; nothing is posted now, and none counts as shown.
    expect(notifier.shown, isEmpty);
    expect(settings.shownReminders, isEmpty);
    expect(settings.armedReminders, isEmpty);
  });

  test('arming_again_keeps_the_rhythm_and_the_one_in_the_shade', () async {
    engine.nagsResult = [nag('pills', nowMs - minute)];
    final s = make();
    await s.replan();
    notifier.posted.add(nagId('pills'));
    clock.set(testNow.add(const Duration(minutes: 7)));
    await s.replan();
    expect(notifier.repeating.single.start, at(nowMs - minute));
    expect(notifier.posted, {nagId('pills')});
    expect(notifier.shown, isEmpty);
  });

  test('completed_or_deleted_stops_and_leaves_the_shade', () async {
    engine.nagsResult = [nag('a', nowMs - minute), nag('b', nowMs - minute)];
    final s = make();
    await s.replan();
    notifier.posted.addAll([nagId('a'), nagId('b')]);
    engine.nagsResult = [nag('b', nowMs - minute)];
    await s.replan();
    expect(notifier.repeating.map((r) => r.id), [nagId('b')]);
    expect(notifier.posted, {nagId('b')});

    // Another process (a background run) stops the rest.
    engine.nagsResult = [];
    await make().replan();
    expect(notifier.repeating, isEmpty);
    expect(notifier.posted, isEmpty);
  });

  test('another_time_or_occurrence_takes_down_the_old_one', () async {
    engine.nagsResult = [nag('a', nowMs - minute)];
    final s = make();
    await s.replan();
    notifier.posted.add(nagId('a'));
    engine.nagsResult = [nag('a', nowMs + 60 * minute)];
    await s.replan();
    expect(notifier.posted, isEmpty);
    expect(notifier.repeating.single.start, at(nowMs + 60 * minute));
  });

  test('turned_off_it_does_not_remind_once_more', () async {
    final due = nowMs - 10 * minute;
    engine.nagsResult = [nag('a', due)];
    final s = make();
    await s.replan();
    // Now an ordinary reminder, ten minutes late.
    engine.nagsResult = [];
    engine.remindersResult = [
      ReminderDto(task: 'a', title: 'T a', fireAt: due, allDay: false),
    ];
    await s.replan();
    expect(notifier.shown, isEmpty);
    expect(notifier.repeating, isEmpty);
    // Moved to a new time, it reminds as usual.
    final later = nowMs + 5 * minute;
    engine.remindersResult = [
      ReminderDto(task: 'a', title: 'T a', fireAt: later, allDay: false),
    ];
    await s.replan();
    expect(notifier.pending.single.at, at(later));
  });

  test('turned_off_after_a_stopped_run_it_still_reminds_once', () async {
    final due = nowMs + 10 * minute;
    engine.nagsResult = [nag('a', due)];
    await make().replan();
    notifier.stopArming = true;
    await expectLater(make().replan(), throwsStateError);
    expect(notifier.repeating, isEmpty);
    notifier.stopArming = false;

    // Its time passes with nothing armed, then it stops repeating.
    clock.set(at(due + 2 * minute));
    engine.nagsResult = [];
    engine.remindersResult = [
      ReminderDto(task: 'a', title: 'T a', fireAt: due, allDay: false),
    ];
    await make().replan();
    expect(notifier.shown.map((s) => s.title), ['Late: T a']);
  });

  test('completed_after_a_stopped_run_it_leaves_the_shade', () async {
    engine.nagsResult = [nag('a', nowMs - minute)];
    await make().replan();
    notifier.posted.add(nagId('a'));
    notifier.stopArming = true;
    await expectLater(make().replan(), throwsStateError);
    notifier.stopArming = false;
    engine.nagsResult = [];
    await make().replan();
    expect(notifier.posted, isEmpty);
  });

  test('the_single_reminder_stays_until_the_repeating_one_shows', () async {
    final due = nowMs - minute;
    engine.remindersResult = [
      ReminderDto(task: 'a', title: 'T a', fireAt: due, allDay: false),
    ];
    final s = make();
    await s.replan();
    expect(notifier.posted, hasLength(1));
    engine.remindersResult = [];
    engine.nagsResult = [nag('a', due)];
    await s.replan();
    expect(notifier.repeating, hasLength(1));
    expect(notifier.posted, hasLength(1));
    notifier.posted.add(nagId('a'));
    await s.replan();
    expect(notifier.posted, {nagId('a')});
  });

  test('runs_again_when_the_first_occurrence_ends', () async {
    final s = make();
    engine.nagsResult = [
      nag('weekly', nowMs - minute, until: nowMs + 900 * minute),
      nag('daily', nowMs - minute, until: nowMs + 300 * minute),
      nag('once', nowMs - minute),
    ];
    await s.replan();
    // A second after its last reminder: see the next test.
    expect(notifier.replanAtUtc, at(nowMs + 299 * minute + 1000));
    engine.nagsResult = [nag('once', nowMs - minute)];
    await s.replan();
    expect(notifier.replanAtUtc, isNull);
  });

  test('none_at_the_moment_an_occurrence_ends', () async {
    // 9 PM, every 15 minutes, until midnight.
    final start = nowMs + minute, until = start + 180 * minute;
    engine.nagsResult = [nag('a', start, until: until)];
    final s = make();
    await s.replan();
    expect(notifier.repeating, hasLength(1));
    expect(notifier.replanAtUtc, at(until - 15 * minute + 1000));
    notifier.posted.add(nagId('a'));
    clock.set(at(until - 15 * minute + 1000));
    await s.replan();
    expect(notifier.repeating, isEmpty);
    expect(notifier.posted, {nagId('a')});
    expect(notifier.replanAtUtc, at(until));
  });

  test('inexact_without_the_permission', () async {
    notifier.exact = false;
    engine.nagsResult = [nag('a', nowMs)];
    await make().replan();
    expect(notifier.repeating.single.exact, isFalse);
  });

  test('they_come_first_under_the_alarm_cap', () async {
    engine.nagsResult = [for (var i = 0; i < 5; i++) nag('n$i', nowMs)];
    engine.remindersResult = [
      for (var i = 0; i < maxScheduled; i++)
        ReminderDto(
          task: 't$i',
          title: 't',
          fireAt: nowMs + (i + 1) * minute,
          allDay: false,
        ),
    ];
    await make().replan();
    expect(notifier.repeating, hasLength(5));
    expect(notifier.pending, hasLength(maxScheduled - 5));

    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    try {
      await make().replan();
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
    expect(notifier.pending, hasLength(maxScheduledIos - 5));
    expect(notifier.pending.first.title, 't');
  });
}
