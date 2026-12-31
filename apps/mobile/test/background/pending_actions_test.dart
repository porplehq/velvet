import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_local_notifications/flutter_local_notifications.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:velvet/src/background/background.dart';
import 'package:velvet/src/background/pending_actions.dart';
import 'package:velvet/src/core/engine.dart';
import 'package:velvet/src/reminders/notifier.dart';
import 'package:velvet/src/reminders/reminder_scheduler.dart';
import 'package:velvet/src/rust/api/types.dart';
import 'package:velvet/src/state/secret_store.dart';
import 'package:velvet/src/state/settings.dart';
import 'package:velvet/src/ui/common/undo_snackbar.dart';
import 'package:shared_preferences/shared_preferences.dart';

import '../support/fake_engine.dart';
import '../support/fake_reminders.dart';
import '../support/fakes.dart';
import '../support/pump_app.dart' show testNow;

NotificationResponse _complete(String id) => NotificationResponse(
  notificationResponseType: NotificationResponseType.selectedNotificationAction,
  actionId: actionComplete,
  payload: id,
);

Future<AppSettings> _settings() async {
  SharedPreferences.setMockInitialValues({});
  return AppSettings.load();
}

/// Notes its syncs and replans in [did], and does neither.
class _LoggingContext extends BackgroundContext {
  _LoggingContext(EngineApi engine, AppSettings settings, this.did)
    : super(
        engine,
        settings,
        SecretStore(),
        ReminderScheduler(engine, settings, FakeNotifier(), FakeClock(testNow)),
      );

  final List<String> did;

  @override
  Future<void> syncIfSynced() async => did.add('sync');
  @override
  Future<void> replan() async => did.add('replan');
}

void main() {
  test('mark_completed_is_kept_when_the_engine_does_not_open', () async {
    final s = await _settings();
    await runNotificationAction(
      _complete('t1'),
      open: () async => throw Exception('open timed out'),
      loadSettings: () async => s,
    );
    await runNotificationAction(
      _complete('t1'),
      open: () async => throw Exception('open timed out'),
      loadSettings: () async => s,
    );
    expect(s.pendingActions, [completeAction('t1')]);
  });

  test('a_widget_tap_whose_own_run_never_came_is_done_later', () async {
    final s = await _settings();
    final done = <String>[];
    final engine = FakeEngineApi();
    final ran = await replayPendingActions(
      engine,
      s,
      taps: () async => ['b|5'],
      tapDone: (k) async => done.add(k),
    );
    expect(ran, 1);
    expect(engine.commands, [
      const CommandDto.completeReminded(id: 'b', fireAt: 5),
    ]);
    expect(done, ['b|5']);
  });

  test('a_widget_tap_completes_its_occurrence_and_clears_its_mark', () async {
    final s = await _settings();
    final done = <String>[];
    final engine = FakeEngineApi();
    Future<bool> tap(Future<BackgroundContext> Function() open) => runWidgetTap(
      'b|5',
      open: open,
      loadSettings: () async => s,
      done: (k) async => done.add(k),
    );

    // No engine: the row stays marked, and the completion is kept.
    await tap(() async => throw Exception('open timed out'));
    expect(done, isEmpty);
    expect(s.pendingActions, ['complete:b|5']);
    await replayPendingActions(engine, s, tapDone: (k) async => done.add(k));
    expect(done, ['b|5']);

    await tap(
      () async => BackgroundContext(
        engine,
        s,
        SecretStore(),
        ReminderScheduler(
          engine,
          s,
          FakeNotifier(),
          FakeClock(testNow),
          policy: FakePolicy.byTime(),
        ),
      ),
    );
    expect(done, ['b|5', 'b|5']);
    expect(engine.commands, [
      const CommandDto.completeReminded(id: 'b', fireAt: 5),
      const CommandDto.completeReminded(id: 'b', fireAt: 5),
    ]);
  });

  test(
    'a_widget_tap_replans_before_its_sync_which_is_a_run_of_its_own',
    () async {
      final s = await _settings();
      final did = <String>[];
      final engine = FakeEngineApi();
      Future<void> tap(Future<void> Function() syncLater) => runWidgetTap(
        'b|5',
        open: () async => _LoggingContext(engine, s, did),
        loadSettings: () async => s,
        done: (_) async => did.add('done'),
        syncLater: syncLater,
      );

      // On this device only: nothing to sync.
      await tap(() async => did.add('sync later'));
      expect(did, ['replan', 'done']);

      s.account = const AccountRecord(
        email: 'a@example.test',
        clientId: 'uuid-1',
        keyFormat: 2,
      );
      did.clear();
      await tap(() async => did.add('sync later'));
      expect(did, ['replan', 'done', 'sync later']);

      // A tap that was kept: its row isn't let back before the replan either.
      did.clear();
      await s.addPendingAction('complete:a|5');
      await tap(() async => did.add('sync later'));
      expect(did, ['replan', 'done', 'done', 'sync later']);

      // It can't be started: synced here.
      did.clear();
      await tap(() async => throw Exception('no plugin'));
      expect(did, ['replan', 'done', 'sync', 'replan']);

      // "Mark completed" on a notification: the widgets don't wait either.
      did.clear();
      await runNotificationAction(
        _complete('t1'),
        open: () async => _LoggingContext(engine, s, did),
        loadSettings: () async => s,
      );
      expect(did, ['replan', 'sync', 'replan']);
    },
  );

  test('pending_actions_replay_once_and_clear', () async {
    final s = await _settings();
    await s.addPendingAction(completeAction('a'));
    await s.addPendingAction(completeAction(reminderPayload('b', 5)));
    await s.addPendingAction(completeAction('a'));
    final engine = FakeEngineApi();
    expect(await replayPendingActions(engine, s), 2);
    expect(engine.commands, [
      const CommandDto.complete(id: 'a'),
      const CommandDto.completeReminded(id: 'b', fireAt: 5),
    ]);
    expect(s.pendingActions, isEmpty);
    expect(await replayPendingActions(engine, s), 0);
    expect(engine.commands, hasLength(2));
  });

  testWidgets('a_replayed_action_takes_a_showing_undo_away', (tester) async {
    final s = await _settings();
    await s.addPendingAction(completeAction('a'));
    final messenger = GlobalKey<ScaffoldMessengerState>();
    await tester.pumpWidget(
      MaterialApp(scaffoldMessengerKey: messenger, home: const Scaffold()),
    );
    Future<void> show() async {
      showUndoSnackbar(messenger.currentState!, 'Task deleted', () {});
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 500));
      expect(find.text('Undo'), findsOneWidget);
    }

    await show();
    final engine = FakeEngineApi();
    final gate = engine.execGate = Completer<void>();
    final replay = replayPendingActions(engine, s, taps: () async => []);
    await tester.pumpAndSettle();
    expect(engine.commands, [const CommandDto.complete(id: 'a')]);
    expect(find.text('Undo'), findsNothing);

    // One that an earlier command showed while this one waited.
    await show();
    gate.complete();
    expect(await replay, 1);
    await tester.pumpAndSettle();
    expect(find.text('Undo'), findsNothing);
  });

  test('a_failing_replay_keeps_the_action_a_missing_task_drops_it', () async {
    final s = await _settings();
    await s.addPendingAction(completeAction('a'));
    final engine = FakeEngineApi()
      ..failNext = const VelvetException('storage', 'x');
    expect(await replayPendingActions(engine, s), 0);
    expect(s.pendingActions, [completeAction('a')]);
    engine.failNext = const VelvetException('not_found', 'x');
    await replayPendingActions(engine, s);
    expect(s.pendingActions, isEmpty);
  });

  test('a_failing_workmanager_init_still_attaches_the_mode_listener', () async {
    SharedPreferences.setMockInitialValues({'mode': 'local'});
    final s = await AppSettings.load();
    final applied = <String>[];
    await setUpBackgroundSync(
      s,
      initialize: () async => throw Exception('no plugin'),
      apply: (settings, {required replace}) async =>
          applied.add('${settings.mode.name}:$replace'),
    );
    // Registered at start even in local mode (the replan must keep running).
    expect(applied, ['local:false']);
    // An account makes the device synced.
    s.account = const AccountRecord(
      email: 'a@example.test',
      clientId: 'uuid-1',
      keyFormat: 2,
    );
    await Future<void>.delayed(Duration.zero);
    expect(applied, ['local:false', 'synced:true']);
  });

  test('periodic_run_is_registered_in_both_modes_network_only_to_sync', () {
    expect(backgroundNeedsNetwork(DeviceMode.synced), isTrue);
    expect(backgroundNeedsNetwork(DeviceMode.local), isFalse);
  });
}
