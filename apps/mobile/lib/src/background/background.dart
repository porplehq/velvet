import 'dart:async';
import 'dart:io';
import 'dart:ui' show DartPluginRegistrant;

import 'package:flutter/foundation.dart';
import 'package:flutter_local_notifications/flutter_local_notifications.dart';
import 'package:flutter_timezone/flutter_timezone.dart';
import 'package:path_provider/path_provider.dart';
import 'package:timezone/data/latest.dart' as tzdata;
import 'package:workmanager/workmanager.dart';

import '../account/session_sync.dart';
import '../core/engine.dart';
import '../platform/platform_info.dart';
import '../push/push_service.dart';
import '../push/unified_push_port.dart';
import '../reminders/notifier.dart';
import '../reminders/reminder_scheduler.dart';
import '../state/clock.dart';
import '../state/secret_store.dart';
import '../state/settings.dart';
import '../util/bounded.dart';
import '../widgets/home_widgets.dart';
import '../state/device_tz.dart';
import 'pending_actions.dart';

/// The Workmanager task name and the unique name of the periodic request.
const syncTaskName = 'velvet.sync';

/// The one-off task of `ReplanReceiver.kt`.
const replanTaskName = 'velvet.replan';

/// The one-off task of a completion tapped in a home screen widget
/// (`WidgetTaps.kt`).
const widgetTapTaskName = 'velvet.tap';

/// The unique name of the sync after such a completion.
const widgetSyncName = 'velvet.tap.sync';

/// Everything a background isolate needs, built without any Flutter UI state:
/// the settings from SharedPreferences, the secret store, the process-wide
/// engine (the same directory the app uses; `open` is a no-op if it is
/// already open) and the reminder scheduler.
class BackgroundContext {
  /// [open] builds the real one; tests pass fakes.
  @visibleForTesting
  BackgroundContext(this.engine, this.settings, this.secrets, this.scheduler);

  final EngineApi engine;
  final AppSettings settings;
  final SecretStore secrets;
  final ReminderScheduler scheduler;

  static Future<BackgroundContext> open() async {
    DartPluginRegistrant.ensureInitialized();
    // Each wait is bounded and named in the log: a background run that never
    // answered would hold the worker (and the engine's open lock) for ever.
    const step = Duration(seconds: 20);
    await bounded('initRust', initRust(), step);
    tzdata.initializeTimeZones();
    final support = await bounded(
      'app directory',
      getApplicationSupportDirectory(),
      step,
    );
    final dir = Directory('${support.path}/velvet')
      ..createSync(recursive: true);
    final zone = usableZone(
      (await bounded(
        'device time zone',
        FlutterTimezone.getLocalTimezone(),
        step,
      )).identifier,
    );
    final engine = RustEngineApi();
    await bounded('open engine', engine.open(dir.path, zone), step);
    // The process may be alive from an earlier run, with the engine opened in
    // another zone: `open` is then a no-op, so apply the device's zone.
    try {
      await bounded('set time zone', engine.setTz(zone), step);
    } on Object catch (e) {
      debugPrint('background setTz failed: ${e.runtimeType}');
    }
    final settings = await bounded('load settings', AppSettings.load(), step);
    final secrets = SecretStore();
    final notifier = LocalNotifier(FlutterLocalNotificationsPlugin());
    // Taps are handled by the app, not here.
    await bounded('notifier init', notifier.init((_) {}), step);
    final scheduler = ReminderScheduler(
      engine,
      settings,
      notifier,
      const Clock(),
      widgets: HomeWidgets(engine, settings, const Clock(), support),
    );
    return BackgroundContext(engine, settings, secrets, scheduler);
  }

  /// One sync attempt when the device is in synced mode: the app's own
  /// (`syncAttempt`), with its move check. It reads every secret fresh,
  /// makes no request without a stored session, never writes a session, and
  /// never adopts a pending key.
  /// Never throws: an unreachable server (or any other failure) is normal
  /// here, the next run tries again. Only the status and the error's kind or
  /// type are logged, never its text.
  Future<void> syncIfSynced() async {
    if (settings.mode != DeviceMode.synced) return;
    try {
      final a = await syncAttempt(
        SessionDeps(
          engine: engine,
          settings: settings,
          secrets: secrets,
          background: true,
        ),
      );
      if (a.status != SyncStatus.idle || a.changed) {
        debugPrint(
          'background sync: ${a.status.name}'
          '${a.changed ? ' (changed)' : ''}'
          '${a.failure == null ? '' : ' (${a.failure})'}',
        );
      }
    } on Object catch (e) {
      debugPrint('background sync failed: ${e.runtimeType}');
    }
  }

  /// Sends the push registration again when it is a day old (see
  /// [PushService.refreshIfDue], which needs no plugin and no `start`).
  /// Never throws; logs by type only.
  Future<void> refreshPush() async {
    try {
      await PushService(
        engine: engine,
        settings: settings,
        secrets: secrets,
        platform: const PlatformInfo(),
      ).refreshIfDue();
    } on Object catch (e) {
      debugPrint('background push refresh failed: ${e.runtimeType}');
    }
  }

  /// Plans and arms reminders; failures are logged by type only.
  Future<void> replan() async {
    try {
      await scheduler.replan();
    } on Object catch (e) {
      debugPrint('background replan failed: ${e.runtimeType}');
    }
  }
}

/// The background sync in progress in this isolate (a worker run or a push),
/// so a second one does not start. Dart statics are per isolate: this guards
/// the runs of one isolate only (see [runPushSync]).
Future<void>? _syncGuard;

/// Runs [body] unless a background sync is in progress; true if it ran. The
/// guard is held until [body] has finished, whatever happens to its caller.
Future<bool> _exclusive(Future<void> Function() body) async {
  if (_syncGuard != null) return false;
  final run = body();
  _syncGuard = run.then((_) {}, onError: (_) {});
  try {
    await run;
  } finally {
    _syncGuard = null;
  }
  return true;
}

/// One run of the `velvet.sync` task: open the engine, sync when synced,
/// replan, and send the push registration again when it is a day old. Always
/// succeeds: an unreachable server posts nothing and returns success, so the
/// retry comes at the next period. Does nothing while a push sync runs.
Future<bool> runSyncTask({
  Future<BackgroundContext> Function() open = BackgroundContext.open,
}) async {
  try {
    final ran = await _exclusive(() async {
      final c = await open();
      c.settings.lastBackgroundRun = DateTime.now().millisecondsSinceEpoch;
      await _replayThen(c, () async {
        await c.syncIfSynced();
        await c.refreshPush();
        await c.replan();
      });
    });
    if (!ran) debugPrint('background task skipped: a sync is running');
  } on Object catch (e) {
    debugPrint('background task failed: ${e.runtimeType}');
  }
  return true;
}

/// One run of the `velvet.replan` task: an occurrence of a task that keeps
/// reminding has ended. It makes no request, so nothing holds it up.
Future<bool> runReplanTask({
  Future<BackgroundContext> Function() open = BackgroundContext.open,
}) async {
  try {
    final c = await open();
    await _replayThen(c, c.replan);
  } on Object catch (e) {
    debugPrint('replan task failed: ${e.runtimeType}');
  }
  return true;
}

/// How long a push sync may run before its caller stops waiting.
const pushSyncLimit = Duration(minutes: 2);

/// A push arrived while the app is not on screen: replay kept actions, sync
/// when synced, replan. The worker's path, bounded by [limit]. Returns at
/// once when a push sync or the worker is already running in this isolate.
///
/// Limit: the guard is a Dart static, so a push in the plugin's own isolate
/// and a worker run (another isolate of the same process) do not see each
/// other; two syncs can overlap then. They are the same idempotent sync, and
/// the next run converges.
Future<void> runPushSync({
  Future<BackgroundContext> Function() open = BackgroundContext.open,
  Duration limit = pushSyncLimit,
}) async {
  try {
    final ran = await bounded(
      'push sync',
      _exclusive(() async {
        final c = await open();
        await _replayThen(c, () async {
          await c.syncIfSynced();
          await c.replan();
        });
      }),
      limit,
    );
    if (!ran) debugPrint('push sync skipped: a sync is running');
  } on Object catch (e) {
    debugPrint('push sync failed: ${e.runtimeType}');
  }
}

/// The Dart side of a push that starts the app's process with no UI.
///
/// What the unifiedpush plugin does (unifiedpush_android 3.4.1, read from
/// `UnifiedPushService.kt`): when a push arrives and no plugin instance exists,
/// it creates a new `FlutterEngine` and runs
/// `DartEntrypoint.createDefault()`, which is the default `main`, with the
/// argument list `["--unifiedpush-bg"]`. `main` must therefore take
/// `List<String> args`; it needs no `@pragma('vm:entry-point')` (the default
/// entry point is always kept). The engine registers the plugins itself. Once
/// Dart has called `UnifiedPush.initialize`, the message is delivered to its
/// `onMessage`. With an app engine already alive the push goes to that
/// isolate's callbacks instead (see [PushService]).
///
/// Sets only the message handler (the callbacks are per isolate and replaced
/// by `initialize`); endpoint changes arriving while the app is dead are
/// picked up at the next app start, which registers again. Does not
/// `runApp`.
Future<void> runPushBackgroundEntry({
  UnifiedPushPort port = const PluginUnifiedPush(),
  Future<void> Function() sync = runPushSync,
}) async {
  try {
    await port.initialize(
      onNewEndpoint: (_) {},
      onRegistrationFailed: () {},
      onUnregistered: () {},
      onMessage: () {
        debugPrint('push: message (background entry)');
        unawaited(sync());
      },
    );
  } on Object catch (e) {
    debugPrint('push background entry failed: ${e.runtimeType}');
  }
}

/// "Mark completed" from the shade: complete the task, sync when synced, and
/// replan so the notification set matches.
Future<void> runNotificationAction(
  NotificationResponse response, {
  Future<BackgroundContext> Function() open = BackgroundContext.open,
  Future<AppSettings> Function() loadSettings = AppSettings.load,
}) async {
  if (response.actionId != actionComplete) return;
  final payload = response.payload;
  if (payload == null || payload.isEmpty) return;
  final c = await _complete(payload, open, loadSettings);
  if (c != null) await _syncAndReplan(c);
}

/// One run of the `velvet.tap` task: as "Mark completed", for the occurrence
/// in [payload]. It may run twice for one tap; the second does nothing. The tap
/// stays recorded while the completion is kept for later. The sync is a run of its
/// own ([syncLater]): the next tap's run waits for this one to end.
Future<bool> runWidgetTap(
  String? payload, {
  Future<BackgroundContext> Function() open = BackgroundContext.open,
  Future<AppSettings> Function() loadSettings = AppSettings.load,
  Future<void> Function(String key) done = widgetTapDone,
  Future<void> Function() syncLater = _syncAfterTap,
}) async {
  if (payload == null || payload.isEmpty) return true;
  final c = await _complete(payload, open, loadSettings, done);
  if (c == null) return true;
  await done(payload);
  if (c.settings.mode != DeviceMode.synced) return true;
  try {
    await syncLater();
  } on Object catch (e) {
    debugPrint('sync after a widget tap not started: ${e.runtimeType}');
    await _syncAndReplan(c);
  }
  return true;
}

/// Syncs once there is a network. After one that is still running: that one may
/// have sent its changes already.
Future<void> _syncAfterTap() => Workmanager().registerOneOffTask(
  widgetSyncName,
  syncTaskName,
  constraints: Constraints(networkType: NetworkType.connected),
  existingWorkPolicy: ExistingWorkPolicy.append,
);

/// Replays the kept actions, then runs [work], which has to replan. Only then are
/// the taps in a widget [done]: until its data is written again, a row that has
/// gone would come back.
Future<void> _replayThen(
  BackgroundContext c,
  Future<void> Function() work, [
  Future<void> Function(String key) done = widgetTapDone,
]) async {
  final keys = <String>[];
  await replayPendingActions(
    c.engine,
    c.settings,
    tapDone: (k) async => keys.add(k),
  );
  try {
    await work();
  } finally {
    for (final k in keys) {
      await done(k);
    }
  }
}

/// Completes and replans, which updates the widgets too: before any sync, which
/// can take long. Null when the engine didn't open: the completion is then kept
/// for the next run.
Future<BackgroundContext?> _complete(
  String payload,
  Future<BackgroundContext> Function() open,
  Future<AppSettings> Function() loadSettings, [
  Future<void> Function(String key) done = widgetTapDone,
]) async {
  final BackgroundContext c;
  try {
    c = await open();
  } on Object catch (e) {
    // The engine did not open in time. Keep the action for the next start,
    // worker run or action instead of dropping it.
    debugPrint('Mark completed deferred: ${e.runtimeType}');
    try {
      final s = await bounded(
        'load settings',
        loadSettings(),
        const Duration(seconds: 20),
      );
      await s.addPendingAction(completeAction(payload));
    } on Object catch (e2) {
      debugPrint('Mark completed could not be kept: ${e2.runtimeType}');
    }
    return null;
  }
  await _replayThen(c, () async {
    try {
      await c.engine.exec(completeCommand(payload));
    } on Object catch (e) {
      debugPrint('Mark completed failed: ${e.runtimeType}');
    }
    await c.replan();
  }, done);
  return c;
}

/// Waits for a push or worker sync in this isolate to end, so two do not
/// overlap.
Future<void> _syncAndReplan(BackgroundContext c) async {
  if (c.settings.mode != DeviceMode.synced) return;
  while (!await _exclusive(() => c.syncIfSynced())) {
    await _syncGuard;
  }
  await c.replan();
}

/// Initialises Workmanager and keeps the periodic run registered. It runs in
/// both modes: the reminder replan must always happen (timers are armed only a
/// week ahead), and the sync step is skipped in local mode. A failing
/// initialise (logged by type) does not skip the mode listener: the
/// registration itself logs and swallows its own failures.
Future<void> setUpBackgroundSync(
  AppSettings settings, {
  Future<void> Function()? initialize,
  Future<void> Function(AppSettings, {required bool replace})? apply,
}) async {
  final doApply = apply ?? applyBackgroundSync;
  try {
    await bounded(
      'workmanager init',
      initialize != null
          ? initialize()
          : Workmanager().initialize(callbackDispatcher),
      const Duration(seconds: 10),
    );
  } on Object catch (e) {
    debugPrint('background sync unavailable: ${e.runtimeType}');
  }
  var syncedBefore = settings.mode == DeviceMode.synced;
  settings.addListener(() {
    final synced = settings.mode == DeviceMode.synced;
    if (synced == syncedBefore) return;
    syncedBefore = synced;
    // The network requirement follows the mode, so the request is replaced.
    unawaited(doApply(settings, replace: true));
  });
  unawaited(doApply(settings, replace: false));
}

/// "Mark completed" arrives here, on a background isolate of the app's one
/// process (also when the app is not running).
@pragma('vm:entry-point')
Future<void> reminderBackgroundHandler(NotificationResponse response) =>
    runNotificationAction(response);

/// The Workmanager entry point (its own isolate).
@pragma('vm:entry-point')
void callbackDispatcher() {
  Workmanager().executeTask((task, input) async {
    return switch (task) {
      syncTaskName => runSyncTask(),
      replanTaskName => runReplanTask(),
      widgetTapTaskName => runWidgetTap(input?['payload'] as String?),
      _ => true,
    };
  });
}

/// Whether the periodic run needs a network: only to sync.
bool backgroundNeedsNetwork(DeviceMode mode) => mode == DeviceMode.synced;

/// Registers the periodic run: every 15 minutes (the Android minimum), in
/// both modes. With a network only when synced (local mode makes no request,
/// and a replan must not wait for one). Kept if already registered, unless
/// [replace] (the mode changed).
Future<void> registerBackgroundSync(
  AppSettings settings, {
  bool replace = false,
}) => Workmanager().registerPeriodicTask(
  syncTaskName,
  syncTaskName,
  frequency: const Duration(minutes: 15),
  constraints: Constraints(
    networkType: backgroundNeedsNetwork(settings.mode)
        ? NetworkType.connected
        : NetworkType.notRequired,
  ),
  existingWorkPolicy: replace
      ? ExistingPeriodicWorkPolicy.update
      : ExistingPeriodicWorkPolicy.keep,
);

/// Keeps the periodic request registered. Logs and swallows failures.
Future<void> applyBackgroundSync(
  AppSettings settings, {
  required bool replace,
}) async {
  try {
    await registerBackgroundSync(settings, replace: replace);
  } on Object catch (e) {
    debugPrint('background sync registration failed: ${e.runtimeType}');
  }
}
