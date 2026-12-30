import 'dart:async';

import 'package:clock/clock.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter_local_notifications/flutter_local_notifications.dart';
import 'package:permission_handler/permission_handler.dart';
import 'package:timezone/timezone.dart' as tz;
import 'package:velvet_android/velvet_android.dart';

import '../rust/api/types.dart';

/// Action ids, as the plugin reports them back.
const actionComplete = 'complete';
const actionReschedule = 'reschedule';

/// A notification's payload: its task, and the moment (epoch ms) it was for.
String reminderPayload(String taskId, int fireAt) => '$taskId|$fireAt';

/// The task of a payload. One from an older Velvet is the
/// task id alone.
String payloadTask(String payload) => payload.split('|').first;

/// "Mark completed" on a notification: only the occurrence it was for, as a
/// missed repeat has moved on to another by the next one's day.
CommandDto completeCommand(String payload) {
  final parts = payload.split('|');
  final fireAt = parts.length == 2 ? int.tryParse(parts[1]) : null;
  return fireAt == null
      ? CommandDto.complete(id: parts.first)
      : CommandDto.completeReminded(id: parts.first, fireAt: fireAt);
}

const _channelTimed = 'timed';
const _channelDue = 'due';
const _channelNag = 'nag';

/// The iOS category that has the two actions.
const _iosCategory = 'reminder';

bool get _ios => defaultTargetPlatform == TargetPlatform.iOS;

/// Asks for no permission (see [Permissions]). Both actions open the app.
DarwinInitializationSettings _iosSettings() => DarwinInitializationSettings(
  requestAlertPermission: false,
  requestSoundPermission: false,
  requestBadgePermission: false,
  notificationCategories: [
    DarwinNotificationCategory(
      _iosCategory,
      actions: [
        for (final (id, title) in const [
          (actionComplete, 'Mark completed'),
          (actionReschedule, 'Reschedule'),
        ])
          DarwinNotificationAction.plain(
            id,
            title,
            options: {DarwinNotificationActionOption.foreground},
          ),
      ],
    ),
  ],
);

NotificationDetails _onBoth(AndroidNotificationDetails android) =>
    NotificationDetails(
      android: android,
      iOS: const DarwinNotificationDetails(categoryIdentifier: _iosCategory),
    );

/// The OS notifications the scheduler drives. [LocalNotifier] is the real one;
/// tests use a fake.
abstract class Notifier {
  /// Shows a notification now. [allDay] picks the channel.
  Future<void> show(
    int id,
    String title,
    String? body,
    String payload, {
    required bool allDay,
  });

  /// Schedules one for [atUtc]. [exact] asks for an exact alarm.
  Future<void> schedule(
    int id,
    String title,
    String? body,
    String payload,
    DateTime atUtc, {
    required bool exact,
    required bool allDay,
  });

  /// Shows one at [startUtc] and again every [everyMinutes], until cancelled,
  /// each with a sound and in place of the last. A start in the past keeps
  /// its rhythm: the next one comes within an interval. Without Dart, and
  /// also after a restart.
  Future<void> repeat(
    int id,
    String title,
    String payload,
    DateTime startUtc,
    int everyMinutes, {
    required bool exact,
  });

  /// Runs a replan at [atUtc] with no app open; null cancels it.
  Future<void> replanAt(DateTime? atUtc);

  /// Cancels every scheduled (not yet shown) notification. Ones already in
  /// the shade stay.
  Future<void> cancelAll();

  /// Whether exact alarms are allowed right now.
  Future<bool> canExact();

  /// Ids of this app's notifications currently in the shade.
  Future<Set<int>> activeIds();

  /// Ids of the timers the OS still holds: scheduled and not yet fired. A
  /// timer that fired is gone from this list even if it was dismissed since.
  Future<Set<int>> pendingIds();

  /// Removes one notification (shown or scheduled) by id.
  Future<void> cancel(int id);
}

/// A stable positive 31-bit id for a reminder key (FNV-1a).
int notificationId(String key) {
  var h = 0x811c9dc5;
  for (final u in key.codeUnits) {
    h = ((h ^ u) * 0x01000193) & 0xffffffff;
  }
  return h & 0x7fffffff;
}

AndroidNotificationDetails _details(bool allDay) => _reminderDetails(
  allDay ? _channelDue : _channelTimed,
  allDay ? 'Tasks due' : 'Timed tasks',
  onlyAlertOnce: true,
);

/// Its own channel, so its sound and Do Not Disturb rules can differ.
final _nagDetails = _reminderDetails(
  _channelNag,
  'Keep reminding',
  onlyAlertOnce: false,
);

AndroidNotificationDetails _reminderDetails(
  String channel,
  String name, {
  required bool onlyAlertOnce,
}) => AndroidNotificationDetails(
  channel,
  name,
  importance: Importance.high,
  priority: Priority.high,
  icon: 'ic_stat_velvet',
  category: AndroidNotificationCategory.reminder,
  autoCancel: true,
  onlyAlertOnce: onlyAlertOnce,
  visibility: NotificationVisibility.private,
  actions: const [
    AndroidNotificationAction(actionComplete, 'Mark completed'),
    AndroidNotificationAction(
      actionReschedule,
      'Reschedule',
      showsUserInterface: true,
    ),
  ],
);

/// The notification id of a task that keeps reminding: one per task.
int nagId(String taskId) => notificationId('nag:$taskId');

/// flutter_local_notifications on Android and iOS.
class LocalNotifier implements Notifier {
  LocalNotifier(this.plugin);

  final FlutterLocalNotificationsPlugin plugin;

  /// Registers the plugin. [onResponse] gets taps and foreground actions;
  /// [onBackground] (a top-level entry point) gets "Mark completed". A
  /// background isolate passes none, so it replaces nothing.
  Future<void> init(
    DidReceiveNotificationResponseCallback onResponse, {
    DidReceiveBackgroundNotificationResponseCallback? onBackground,
  }) async {
    try {
      await plugin.initialize(
        settings: InitializationSettings(
          android: const AndroidInitializationSettings('ic_stat_velvet'),
          iOS: _iosSettings(),
        ),
        onDidReceiveNotificationResponse: onResponse,
        onDidReceiveBackgroundNotificationResponse: onBackground,
      );
    } finally {
      if (!_initDone.isCompleted) _initDone.complete();
    }
  }

  final _initDone = Completer<void>();

  /// Operations wait for [init] (started after the first frame, so the app
  /// never waits on it), but never for long.
  Future<void> _ready() =>
      _initDone.future.timeout(const Duration(seconds: 10), onTimeout: () {});

  @override
  Future<void> show(
    int id,
    String title,
    String? body,
    String payload, {
    required bool allDay,
  }) async {
    await _ready();
    await plugin.show(
      id: id,
      title: title,
      body: body,
      notificationDetails: _onBoth(_details(allDay)),
      payload: payload,
    );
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
    await _ready();
    await plugin.zonedSchedule(
      id: id,
      title: title,
      body: body,
      scheduledDate: tz.TZDateTime.from(atUtc, tz.UTC),
      notificationDetails: _onBoth(_details(allDay)),
      androidScheduleMode: exact
          ? AndroidScheduleMode.exactAllowWhileIdle
          : AndroidScheduleMode.inexactAllowWhileIdle,
      payload: payload,
    );
  }

  /// iOS can only repeat from now on, and has no replan to stop it: it gets the
  /// next one alone.
  Future<void> _nextOnly(
    int id,
    String title,
    String payload,
    DateTime startUtc,
    int everyMinutes,
  ) {
    final late = clock.now().difference(startUtc);
    final every = Duration(minutes: everyMinutes);
    final next = late.isNegative
        ? startUtc
        : startUtc.add(every * (late.inMinutes ~/ everyMinutes + 1));
    return schedule(id, title, null, payload, next, exact: true, allDay: false);
  }

  @override
  Future<void> repeat(
    int id,
    String title,
    String payload,
    DateTime startUtc,
    int everyMinutes, {
    required bool exact,
  }) async {
    if (_ios) return _nextOnly(id, title, payload, startUtc, everyMinutes);
    await _ready();
    // The plugin counts from "now", which it reads from package:clock. Not a
    // documented use: notifier_test pins it for the next upgrade.
    await withClock(
      Clock.fixed(startUtc),
      () => plugin.periodicallyShowWithDuration(
        id: id,
        title: title,
        repeatDurationInterval: Duration(minutes: everyMinutes),
        notificationDetails: NotificationDetails(android: _nagDetails),
        androidScheduleMode: exact
            ? AndroidScheduleMode.exactAllowWhileIdle
            : AndroidScheduleMode.inexactAllowWhileIdle,
        payload: payload,
      ),
    );
  }

  @override
  Future<void> replanAt(DateTime? atUtc) async {
    if (!_ios) await VelvetAndroid.replanAt(atUtc);
  }

  @override
  Future<void> cancelAll() async {
    await _ready();
    await plugin.cancelAllPendingNotifications();
  }

  @override
  Future<Set<int>> activeIds() async {
    await _ready();
    return {
      for (final n in await plugin.getActiveNotifications())
        if (n.id != null) n.id!,
    };
  }

  @override
  Future<Set<int>> pendingIds() async {
    await _ready();
    return {for (final n in await plugin.pendingNotificationRequests()) n.id};
  }

  @override
  Future<void> cancel(int id) async {
    await _ready();
    await plugin.cancel(id: id);
  }

  @override
  Future<bool> canExact() async =>
      _ios || await Permission.scheduleExactAlarm.isGranted;
}
