import 'dart:io';

import 'package:flutter_local_notifications/flutter_local_notifications.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:velvet/src/reminders/notification_responder.dart';
import 'package:velvet/src/reminders/notifier.dart';
import 'package:velvet/src/rust/api/types.dart';

void main() {
  final log = <String>[];
  final responder = NotificationResponder(
    openTask: (id) => log.add('open:$id'),
    reschedule: (id) => log.add('reschedule:$id'),
    complete: (id) async => log.add('complete:$id'),
  );

  setUp(log.clear);

  NotificationResponse resp(
    NotificationResponseType type, {
    String? action,
    String? payload = 'task-1',
  }) => NotificationResponse(
    notificationResponseType: type,
    actionId: action,
    payload: payload,
  );

  test('tap_opens_task', () {
    responder.handle(resp(NotificationResponseType.selectedNotification));
    expect(log, ['open:task-1']);
  });

  test('actions_go_to_their_handlers', () {
    responder.handle(
      resp(
        NotificationResponseType.selectedNotificationAction,
        action: actionComplete,
      ),
    );
    responder.handle(
      resp(
        NotificationResponseType.selectedNotificationAction,
        action: actionReschedule,
      ),
    );
    expect(log, ['complete:task-1', 'reschedule:task-1']);
  });

  test('the_moment_goes_only_to_complete', () {
    final payload = reminderPayload('task-1', 1000);
    responder.handle(
      resp(NotificationResponseType.selectedNotification, payload: payload),
    );
    for (final action in [actionComplete, actionReschedule]) {
      responder.handle(
        resp(
          NotificationResponseType.selectedNotificationAction,
          action: action,
          payload: payload,
        ),
      );
    }
    expect(log, ['open:task-1', 'complete:$payload', 'reschedule:task-1']);
    expect(
      completeCommand(payload),
      const CommandDto.completeReminded(id: 'task-1', fireAt: 1000),
    );
    // A notification from an older Velvet.
    expect(completeCommand('task-1'), const CommandDto.complete(id: 'task-1'));
  });

  test('an_action_removes_its_notification', () {
    final gone = <int>[];
    NotificationResponder(
      openTask: (_) {},
      reschedule: (_) {},
      complete: (_) async {},
      dismiss: (id) async => gone.add(id),
    ).handle(
      const NotificationResponse(
        notificationResponseType:
            NotificationResponseType.selectedNotificationAction,
        actionId: actionReschedule,
        payload: 't',
        id: 42,
      ),
    );
    expect(gone, [42]);
  });

  test('ignores_dismissals_unknown_actions_and_empty_payloads', () {
    responder.handle(resp(NotificationResponseType.notificationDismissed));
    responder.handle(
      resp(NotificationResponseType.selectedNotificationAction, action: 'x'),
    );
    responder.handle(
      resp(NotificationResponseType.selectedNotification, payload: ''),
    );
    responder.handle(
      resp(NotificationResponseType.selectedNotification, payload: null),
    );
    expect(log, isEmpty);
  });

  test('the_manifest_has_no_process_and_the_receivers', () {
    final xml = File(
      'android/app/src/main/AndroidManifest.xml',
    ).readAsStringSync();
    expect(xml, isNot(contains('android:process')));
    for (final p in [
      'POST_NOTIFICATIONS',
      'SCHEDULE_EXACT_ALARM',
      'RECEIVE_BOOT_COMPLETED',
    ]) {
      expect(xml, contains('android.permission.$p'));
    }
    expect(xml, isNot(contains('USE_EXACT_ALARM')));
    // Google Play limits which apps may ask for it.
    expect(xml, isNot(contains('REQUEST_IGNORE_BATTERY_OPTIMIZATIONS')));
    for (final c in [
      'ScheduledNotificationReceiver',
      'ScheduledNotificationBootReceiver',
      'ActionBroadcastReceiver',
      'MY_PACKAGE_REPLACED',
    ]) {
      expect(xml, contains(c));
    }
  });

  test('a_failing_complete_is_caught_not_unhandled', () async {
    final r = NotificationResponder(
      openTask: (_) {},
      reschedule: (_) {},
      complete: (_) async => throw StateError('gone'),
    );
    r.handle(
      const NotificationResponse(
        notificationResponseType:
            NotificationResponseType.selectedNotificationAction,
        actionId: actionComplete,
        payload: 't',
      ),
    );
    await Future<void>.delayed(Duration.zero);
    // An unhandled async error would fail this test.
  });
}
