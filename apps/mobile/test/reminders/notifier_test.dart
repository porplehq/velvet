import 'package:clock/clock.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_local_notifications/flutter_local_notifications.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:velvet/src/reminders/notifier.dart';

/// What [LocalNotifier] sends to the plugin's Android and iOS sides.
void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  const channel = MethodChannel('dexterous.com/flutter/local_notifications');
  final messenger =
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;

  // The plugin counts a repeating notification from package:clock's now, which
  // this app sets to the task's time. A plugin upgrade that stops reading the
  // clock would start every reminder an interval after arming: this fails then.
  test('a_repeating_one_counts_from_the_given_start', () async {
    debugDefaultTargetPlatformOverride = TargetPlatform.android;
    AndroidFlutterLocalNotificationsPlugin.registerWith();
    final calls = <MethodCall>[];
    messenger.setMockMethodCallHandler(channel, (call) async {
      calls.add(call);
      return call.method == 'initialize' ? true : null;
    });
    try {
      final n = LocalNotifier(FlutterLocalNotificationsPlugin());
      await n.init((_) {});
      final start = DateTime.utc(2026, 12, 21, 21);
      await n.repeat(7, 'Pills', 'id|1', start, 15, exact: true);
      final args =
          calls
                  .singleWhere(
                    (c) => c.method == 'periodicallyShowWithDuration',
                  )
                  .arguments
              as Map;
      expect(args['calledAt'], start.millisecondsSinceEpoch);
      expect(args['repeatIntervalMilliseconds'], 15 * 60000);
      expect((args['id'], args['payload']), (7, 'id|1'));
      final android = args['platformSpecifics'] as Map;
      expect(android['scheduleMode'], 'exactAllowWhileIdle');
      expect(android['channelId'], 'nag');
      // It sounds each time.
      expect(android['onlyAlertOnce'], isFalse);
    } finally {
      debugDefaultTargetPlatformOverride = null;
      messenger.setMockMethodCallHandler(channel, null);
    }
  });

  // iOS would start the rhythm at arming, and nothing could stop it.
  test('on_ios_a_repeating_one_is_its_next_time_alone', () async {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    IOSFlutterLocalNotificationsPlugin.registerWith();
    final calls = <MethodCall>[];
    messenger.setMockMethodCallHandler(channel, (call) async {
      calls.add(call);
      return call.method == 'initialize' ? true : null;
    });
    try {
      final n = LocalNotifier(FlutterLocalNotificationsPlugin());
      await n.init((_) {});
      final init = calls.single.arguments as Map;
      expect(init['requestAlertPermission'], isFalse);
      final actions = (init['notificationCategories'] as List).single as Map;
      expect(
        [for (final a in actions['actions'] as List) (a as Map)['identifier']],
        [actionComplete, actionReschedule],
      );

      final start = DateTime.utc(2036, 12, 21, 21);
      Future<String> next(DateTime now) async {
        calls.clear();
        await withClock(
          Clock.fixed(now),
          () => n.repeat(7, 'Pills', 'id|1', start, 15, exact: true),
        );
        final args = calls.single.arguments as Map;
        expect(calls.single.method, 'zonedSchedule');
        final details = args['platformSpecifics'] as Map;
        expect(details['categoryIdentifier'], actions['identifier']);
        return args['scheduledDateTime'] as String;
      }

      expect(
        await next(start.subtract(const Duration(hours: 1))),
        '2036-12-21T21:00:00',
      );
      expect(await next(start), '2036-12-21T21:15:00');
      expect(
        await next(start.add(const Duration(minutes: 31))),
        '2036-12-21T21:45:00',
      );
      expect(await n.canExact(), isTrue);
    } finally {
      debugDefaultTargetPlatformOverride = null;
      messenger.setMockMethodCallHandler(channel, null);
    }
  });
}
