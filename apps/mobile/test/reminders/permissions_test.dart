import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:velvet/src/reminders/permissions.dart';
import 'package:velvet/src/state/settings.dart';
import 'package:shared_preferences/shared_preferences.dart';

import '../support/fake_reminders.dart';

void main() {
  late AppSettings settings;
  late FakePermissionPlatform platform;

  setUp(() async {
    SharedPreferences.setMockInitialValues({});
    settings = await AppSettings.load();
    platform = FakePermissionPlatform();
  });

  Future<(Permissions, BuildContext)> pump(
    WidgetTester tester, {
    bool withContext = true,
  }) async {
    late BuildContext ctx;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (c) {
            ctx = c;
            return const SizedBox();
          },
        ),
      ),
    );
    return (
      Permissions(settings, platform, context: () => withContext ? ctx : null),
      ctx,
    );
  }

  testWidgets('notifications_are_asked_once', (tester) async {
    final (p, _) = await pump(tester);
    await p.ensureNotifications();
    await p.ensureNotifications();
    expect(platform.calls, ['requestNotifications']);
    expect(settings.askedNotifications, isTrue);
  });

  testWidgets('notifications_not_asked_when_already_granted', (tester) async {
    platform.notificationsOn = true;
    final (p, _) = await pump(tester);
    await p.ensureNotifications();
    expect(platform.calls, isEmpty);
  });

  testWidgets('nothing_is_asked_without_a_screen', (tester) async {
    final (p, _) = await pump(tester, withContext: false);
    await p.ensureNotifications();
    await p.ensureExact();
    expect(platform.calls, isEmpty);
    expect(settings.askedNotifications, isFalse);
    expect(settings.askedExactAlarm, isFalse);
  });

  testWidgets('exact_alarm_explains_then_opens_settings_once', (tester) async {
    final (p, _) = await pump(tester);
    final f = p.ensureExact();
    await tester.pumpAndSettle();
    expect(find.text('Alarms & reminders'), findsOneWidget);
    expect(platform.calls, isEmpty);
    await tester.tap(find.text('Open settings'));
    await f;
    expect(platform.calls, ['requestExact']);
    expect(settings.askedExactAlarm, isTrue);

    await p.ensureExact();
    await tester.pumpAndSettle();
    expect(find.text('Alarms & reminders'), findsNothing);
    expect(platform.calls, ['requestExact']);
  });

  testWidgets('declining_the_explanation_is_still_once', (tester) async {
    final (p, _) = await pump(tester);
    final f = p.ensureExact();
    await tester.pumpAndSettle();
    await tester.tap(find.text('Not now'));
    await f;
    expect(platform.calls, isEmpty);
    expect(settings.askedExactAlarm, isTrue);
    await p.ensureExact();
    await tester.pumpAndSettle();
    expect(find.text('Alarms & reminders'), findsNothing);
  });

  testWidgets('exact_not_asked_when_granted', (tester) async {
    platform.exactOn = true;
    final (p, _) = await pump(tester);
    await p.ensureExact();
    expect(find.byType(AlertDialog), findsNothing);
    expect(settings.askedExactAlarm, isFalse);
  });

  testWidgets('settings_buttons_ask_again_and_fall_back_to_app_settings', (
    tester,
  ) async {
    final (p, _) = await pump(tester);
    settings.askedNotifications = true;
    await p.grantNotifications();
    expect(platform.calls, ['requestNotifications', 'openAppSettings']);
    platform.calls.clear();
    await p.grantExact();
    expect(platform.calls, ['requestExact']);
  });
}
