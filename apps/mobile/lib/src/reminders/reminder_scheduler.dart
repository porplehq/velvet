import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:timezone/timezone.dart' as tz;

import '../core/engine.dart';
import '../rust/api/types.dart';
import '../state/clock.dart';
import '../state/settings.dart';
import '../widgets/home_widgets.dart';
import 'notifier.dart';
import 'permissions.dart';
import 'reminder_policy.dart';

/// How far back the engine is asked for reminders: as far as a shown key is
/// kept, so a posted notification is known for that long. The core's own late
/// window decides what still fires.
const _lookBack = Duration(hours: 48);

/// How far ahead timers are armed. A periodic background run re-arms sooner.
const _lookAhead = Duration(days: 7);

/// The most scheduled notifications at once (Android allows a few hundred
/// alarms per app).
const maxScheduled = 400;

/// iOS holds 64 per app and drops the rest without a word.
const maxScheduledIos = 60;

int get _scheduleLimit => defaultTargetPlatform == TargetPlatform.iOS
    ? maxScheduledIos
    : maxScheduled;

/// The web's wording for a reminder that fires after its time.
String lateTitle(String title) => 'Late: $title';

/// Turns the core's reminder plan into OS notifications. It does no policy of
/// its own: [ReminderPolicy] decides, this shows and schedules.
class ReminderScheduler {
  ReminderScheduler(
    this._engine,
    this._settings,
    this._notifier,
    this._clock, {
    ReminderPolicy policy = const CoreReminderPolicy(),
    Permissions? permissions,
    HomeWidgets? widgets,
  }) : _policy = policy,
       _permissions = permissions,
       _widgets = widgets;

  final EngineApi _engine;
  final AppSettings _settings;
  final Notifier _notifier;
  final Clock _clock;
  final ReminderPolicy _policy;
  final Permissions? _permissions;

  /// Updated with every plan: the same changes, and the same day's end, decide
  /// both.
  final HomeWidgets? _widgets;

  Future<void> _tail = Future.value();
  final List<StreamSubscription<Object?>> _subs = [];
  Timer? _debounce;
  Timer? _midnight;
  int? _lastMinutes;
  DeviceMode? _lastMode;
  bool _started = false;
  bool _disposed = false;
  bool _asking = false;

  /// Plans and arms reminders now. Runs one at a time, in call order.
  Future<void> replan() {
    final run = _tail.then((_) => _run());
    _tail = run.then<void>((_) {}, onError: (_) {});
    return run;
  }

  /// Starts replanning on its own triggers: engine changes (debounced
  /// 500 ms), [synced], [zoneChanged], the reminder-time setting, the device
  /// mode and local midnight. Callers also [replan] on start and resume.
  void start({Stream<void>? synced, Stream<void>? zoneChanged}) {
    if (_started) return;
    _started = true;
    _lastMinutes = _settings.reminderMinutes;
    _lastMode = _settings.mode;
    _subs.add(_engine.changes().listen((_) => _later()));
    if (synced != null) _subs.add(synced.listen((_) => _later()));
    if (zoneChanged != null) _subs.add(zoneChanged.listen((_) => _later()));
    _settings.addListener(_settingsChanged);
    _armMidnight();
  }

  void _later() {
    if (_disposed) return;
    _debounce?.cancel();
    _debounce = Timer(const Duration(milliseconds: 500), _fire);
  }

  void _fire() {
    if (_disposed) return;
    replan().catchError(
      (Object e) => debugPrint('replan failed: ${e.runtimeType}'),
    );
  }

  void _settingsChanged() {
    final m = _settings.reminderMinutes;
    final mode = _settings.mode;
    if (m == _lastMinutes && mode == _lastMode) return;
    _lastMinutes = m;
    _lastMode = mode;
    _fire();
  }

  void _armMidnight() {
    _midnight?.cancel();
    final now = tz.TZDateTime.fromMillisecondsSinceEpoch(
      tz.local,
      _clock.now().millisecondsSinceEpoch,
    );
    final next = tz.TZDateTime(tz.local, now.year, now.month, now.day + 1);
    _midnight = Timer(next.difference(now), () {
      _fire();
      _armMidnight();
    });
  }

  void dispose() {
    _disposed = true;
    _debounce?.cancel();
    _midnight?.cancel();
    _settings.removeListener(_settingsChanged);
    for (final s in _subs) {
      s.cancel();
    }
  }

  Future<void> _run() async {
    // Another isolate may have shown reminders since this one loaded.
    try {
      await _settings.reload();
    } on Object catch (e) {
      debugPrint('settings reload failed: ${e.runtimeType}');
    }
    try {
      await _widgets?.update();
    } on Object catch (e) {
      debugPrint('updating the widgets failed: ${e.runtimeType}');
    }
    final nowMs = _clock.now().millisecondsSinceEpoch;
    // Timers the OS fired without Dart are shown by now. One whose time has
    // passed but which the OS still holds never fired (the phone was off, or
    // the app was force-stopped): it is left out of `shown`, so the plan posts
    // it late (within the core's late window).
    final armed = _settings.armedReminders;
    final shownNow = Map<String, int>.of(_settings.shownReminders);
    var pending = const <int>{};
    try {
      pending = await _notifier.pendingIds();
    } on Object catch (e) {
      // Unknown: treat past timers as fired (never a double post).
      debugPrint('listing pending timers failed: ${e.runtimeType}');
    }
    armed.forEach((key, fireAt) {
      if (fireAt <= nowMs && !pending.contains(notificationId(key))) {
        shownNow[key] = fireAt;
      }
    });
    // What this app posted so long ago that the prune below forgets it: taken
    // out of the shade further down, while its id is still known.
    final staleIds = {
      for (final e in shownNow.entries)
        if (e.value < nowMs - _lookBack.inMilliseconds) notificationId(e.key),
    };
    final shown = Map<String, int>.of(_policy.pruneShown(shownNow, nowMs));
    final set = _engine.reminderSet(
      nowMs,
      nowMs - _lookBack.inMilliseconds,
      nowMs + _lookAhead.inMilliseconds,
      _settings.reminderMinutes,
    );
    final list = set.once;
    // A task that no longer keeps reminding was reminded of that time already:
    // it gets no single "Late" one on top.
    final nagsBefore = _settings.armedNags;
    for (final r in list) {
      final start = nagsBefore[r.task];
      if (start != null && start <= nowMs && r.fireAt <= start) {
        shown[_policy.key(r)] = r.fireAt;
      }
    }
    final plan = _policy.plan(list, nowMs, shown);

    for (final f in plan.fireNow) {
      final r = f.reminder;
      try {
        await _notifier.show(
          notificationId(f.key),
          f.late_ ? lateTitle(r.title) : r.title,
          null,
          reminderPayload(r.task, r.fireAt),
          allDay: r.allDay,
        );
        shown[f.key] = r.fireAt;
      } on Object catch (e) {
        // Not recorded, so the next replan tries again.
        debugPrint('show failed: ${e.runtimeType}');
      }
    }
    await _settings.saveShown(
      shown,
      prune: (m) => _policy.pruneShown(m, nowMs),
    );

    // A posted notification whose reminder is gone (the task was completed,
    // deleted or moved to another time) is taken down.
    final current = {for (final r in list) notificationId(_policy.key(r))};
    final nagsNow = {for (final n in set.nags) n.task: n.start};
    final known = {for (final k in shown.keys) notificationId(k)};
    try {
      final active = await _notifier.activeIds();
      // One that keeps reminding goes when it stopped or starts anew. The
      // single reminder of its time stays until the repeating one replaces it.
      for (final e in nagsBefore.entries) {
        final id = nagId(e.key);
        if (nagsNow[e.key] != e.value && active.remove(id)) {
          await _notifier.cancel(id);
        }
      }
      for (final n in set.nags) {
        if (!active.contains(nagId(n.task))) {
          current.add(notificationId(_policy.key(_single(n))));
        }
      }
      for (final id in active) {
        final stale = staleIds.contains(id) && !known.contains(id);
        if ((known.contains(id) || stale) && !current.contains(id)) {
          await _notifier.cancel(id);
        }
      }
    } on Object catch (e) {
      debugPrint('cleaning the shade failed: ${e.runtimeType}');
    }

    // The notes never say more than Android holds: a run that stops from here
    // on posts what it missed late, instead of counting it as shown. Those
    // already repeating stay noted, to take them out of the shade.
    await _settings.saveArmed(const {});
    await _settings.saveArmedNags({
      for (final e in nagsBefore.entries)
        if (e.value <= nowMs) e.key: e.value,
    });
    await _notifier.cancelAll();
    final exact = await _notifier.canExact();
    final nags = set.nags.take(_scheduleLimit).toList();
    for (final n in nags) {
      if (!_ringsAgain(n, nowMs)) continue;
      await _notifier.repeat(
        nagId(n.task),
        n.title,
        reminderPayload(n.task, n.fireAt),
        DateTime.fromMillisecondsSinceEpoch(n.start, isUtc: true),
        n.every,
        exact: exact,
      );
    }
    await _settings.saveArmedNags({for (final n in nags) n.task: n.start});
    // The OS can't move a repeating one on to the next occurrence by itself.
    final ends = [for (final n in nags) ?_replanFor(n, nowMs)];
    try {
      await _notifier.replanAt(
        ends.isEmpty
            ? null
            : DateTime.fromMillisecondsSinceEpoch(
                ends.reduce(math.min),
                isUtc: true,
              ),
      );
    } on Object catch (e) {
      debugPrint('arming the next replan failed: ${e.runtimeType}');
    }
    final timers = plan.timers.take(_scheduleLimit - nags.length).toList();
    final nowArmed = <String, int>{};
    for (final t in timers) {
      final r = t.reminder;
      final key = _policy.key(r);
      await _notifier.schedule(
        notificationId(key),
        r.title,
        null,
        reminderPayload(r.task, r.fireAt),
        DateTime.fromMillisecondsSinceEpoch(nowMs + t.inMs, isUtc: true),
        exact: exact,
        allDay: r.allDay,
      );
      nowArmed[key] = r.fireAt;
    }
    await _settings.saveArmed(nowArmed);

    final any =
        plan.fireNow.isNotEmpty || plan.timers.isNotEmpty || nags.isNotEmpty;
    if (any) {
      final timed =
          nags.isNotEmpty ||
          plan.fireNow.any((f) => !f.reminder.allDay) ||
          plan.timers.any((t) => !t.reminder.allDay);
      unawaited(_ask(timed));
    }
  }

  /// The repeating notification has no end of its own, and one due just when the
  /// occurrence ends (9 PM and every 15 minutes: midnight) would come before a
  /// replan could stop it. So it is stopped after the last one before that.
  static bool _ringsAgain(NagDto n, int nowMs) {
    final until = n.until;
    if (until == null) return true;
    final step = n.every * Duration.millisecondsPerMinute;
    final next = n.start > nowMs
        ? n.start
        : n.start + ((nowMs - n.start) ~/ step + 1) * step;
    return next < until;
  }

  /// When [n] needs the next run: after its last reminder, then at its end.
  static int? _replanFor(NagDto n, int nowMs) {
    final until = n.until;
    if (until == null || !_ringsAgain(n, nowMs)) return until;
    final step = n.every * Duration.millisecondsPerMinute;
    return n.start + ((until - 1 - n.start) ~/ step) * step + 1000;
  }

  /// The single reminder that [n] stands for.
  static ReminderDto _single(NagDto n) => ReminderDto(
    task: n.task,
    title: n.title,
    fireAt: n.fireAt,
    allDay: n.allDay,
    nag: n.every,
  );

  /// The permission asks, after the plan is armed so a dialog never holds it
  /// up. Not for a background run: there is no screen to ask on.
  Future<void> _ask(bool timed) async {
    final p = _permissions;
    if (p == null || _asking || _disposed) return;
    _asking = true;
    try {
      await p.ensureNotifications();
      if (timed) {
        await p.ensureExact();
        await p.ensureBatteryExemption();
      }
    } on Object catch (e) {
      debugPrint('permission ask failed: ${e.runtimeType}');
    } finally {
      _asking = false;
    }
  }
}
