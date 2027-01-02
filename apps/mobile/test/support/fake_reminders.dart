import 'package:velvet/src/reminders/notifier.dart';
import 'package:velvet/src/reminders/permissions.dart';
import 'package:velvet/src/reminders/reminder_policy.dart';
import 'package:velvet/src/rust/api/types.dart';

class Shown {
  Shown(this.id, this.title, this.body, this.payload, this.allDay);
  final int id;
  final String title;
  final String? body;
  final String payload;
  final bool allDay;
}

class Scheduled extends Shown {
  Scheduled(
    super.id,
    super.title,
    super.body,
    super.payload,
    this.at,
    this.exact,
    super.allDay,
  );
  final DateTime at;
  final bool exact;
}

class Repeating {
  Repeating(
    this.id,
    this.title,
    this.payload,
    this.start,
    this.every,
    this.exact,
  );
  final int id;
  final String title;
  final String payload;
  final DateTime start;
  final int every;
  final bool exact;
}

class FakeNotifier implements Notifier {
  /// Those that repeat, now armed.
  final List<Repeating> repeating = [];
  DateTime? replanAtUtc;

  @override
  Future<void> repeat(
    int id,
    String title,
    String payload,
    DateTime startUtc,
    int everyMinutes, {
    required bool exact,
  }) async {
    if (stopArming) throw StateError('stopped');
    repeating.removeWhere((r) => r.id == id);
    repeating.add(Repeating(id, title, payload, startUtc, everyMinutes, exact));
  }

  @override
  Future<void> replanAt(DateTime? atUtc) async => replanAtUtc = atUtc;

  final List<Shown> shown = [];

  /// The scheduled notifications now pending.
  final List<Scheduled> pending = [];
  int cancelAllCalls = 0;
  bool exact = true;

  /// Ids in the shade: shown (or fired natively, see [fire]) and not cancelled.
  final Set<int> posted = {};

  /// Makes arming throw, as if Android stopped the app there.
  bool stopArming = false;

  /// Makes `show` throw for a title, to test one failure not stopping a replan.
  String? failShowFor;

  /// What the OS does when a timer's time comes: posts it without Dart.
  void fire(int id) {
    pending.removeWhere((s) => s.id == id);
    posted.add(id);
  }

  @override
  Future<void> show(
    int id,
    String title,
    String? body,
    String payload, {
    required bool allDay,
  }) async {
    if (title == failShowFor) throw StateError('show failed');
    shown.add(Shown(id, title, body, payload, allDay));
    posted.add(id);
  }

  @override
  Future<void> schedule(
    int id,
    String title,
    String? body,
    String payload,
    DateTime atUtc, {
    required bool exact,
    required bool allDay,
  }) async {
    if (stopArming) throw StateError('stopped');
    pending.add(Scheduled(id, title, body, payload, atUtc, exact, allDay));
  }

  @override
  Future<void> cancelAll() async {
    cancelAllCalls++;
    pending.clear();
    repeating.clear();
  }

  @override
  Future<Set<int>> activeIds() async => Set.of(posted);

  @override
  Future<Set<int>> pendingIds() async => {
    for (final p in pending) p.id,
    for (final r in repeating) r.id,
  };

  @override
  Future<void> cancel(int id) async {
    posted.remove(id);
    pending.removeWhere((s) => s.id == id);
    repeating.removeWhere((r) => r.id == id);
  }

  @override
  Future<bool> canExact() async => exact;
}

/// A scripted [ReminderPolicy]: [script] makes the plan from what the engine
/// returned, skipping nothing itself. Keys are `task@fireAt`.
class FakePolicy implements ReminderPolicy {
  FakePolicy(this.script);

  /// A plan where each reminder at or before now fires, the rest wait; those
  /// more than a minute past are late. Test data only: the real rules are the
  /// core's.
  FakePolicy.byTime() : script = _byTime;

  final ReminderPlanDto Function(
    List<ReminderDto> list,
    int nowMs,
    Map<String, int> shown,
  )
  script;

  final List<Map<String, int>> pruned = [];

  static ReminderPlanDto _byTime(
    List<ReminderDto> list,
    int nowMs,
    Map<String, int> shown,
  ) {
    final fire = <FireNowDto>[];
    final timers = <TimerDto>[];
    for (final r in list) {
      final key = '${r.task}@${r.fireAt}';
      if (shown.containsKey(key)) continue;
      if (r.fireAt <= nowMs) {
        fire.add(
          FireNowDto(reminder: r, key: key, late_: nowMs - r.fireAt > 60000),
        );
      } else {
        timers.add(TimerDto(reminder: r, inMs: r.fireAt - nowMs));
      }
    }
    return ReminderPlanDto(fireNow: fire, timers: timers);
  }

  @override
  Map<String, int> pruneShown(Map<String, int> shown, int nowMs) {
    pruned.add(Map.of(shown));
    return shown;
  }

  @override
  ReminderPlanDto plan(
    List<ReminderDto> list,
    int nowMs,
    Map<String, int> shown,
  ) => script(list, nowMs, shown);

  @override
  String key(ReminderDto r) => '${r.task}@${r.fireAt}';
}

class FakePermissionPlatform implements PermissionPlatform {
  bool notificationsOn = false;
  bool exactOn = false;
  final List<String> calls = [];

  @override
  Future<bool> notifications() async => notificationsOn;

  @override
  Future<bool> requestNotifications() async {
    calls.add('requestNotifications');
    return notificationsOn;
  }

  @override
  Future<bool> exactAlarms() async => exactOn;

  @override
  Future<bool> requestExactAlarms() async {
    calls.add('requestExact');
    return exactOn;
  }

  @override
  Future<void> openAppSettings() async => calls.add('openAppSettings');
}
