import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';
import 'package:velvet/src/reminders/permissions.dart';
import 'package:velvet/src/rust/api/types.dart';
import 'package:velvet/src/state/settings.dart';
import 'package:velvet/src/ui/device_io.dart';
import 'package:shared_preferences/shared_preferences.dart';

import '../support/fake_engine.dart';
import '../support/fake_reminders.dart';
import '../support/pump_app.dart';

void main() {
  testWidgets('settings_permissions_row_opens_the_screen_with_states', (
    tester,
  ) async {
    final engine = FakeEngineApi()
      ..listsResult = [summary('My Tasks')]
      ..views[const ListKeyDto.myTasks()] = view(summary('My Tasks'));
    final platform = FakePermissionPlatform()..exactOn = true;
    SharedPreferences.setMockInitialValues({});
    final settings = await AppSettings.load();
    final key = GlobalKey<NavigatorState>();
    await pumpVelvet(
      tester,
      engine,
      navigatorKey: key,
      permissions: Permissions(settings, platform),
      hooks: AppHooks(
        onOpenPermissions: () =>
            GoRouter.of(key.currentContext!).push('/settings/permissions'),
      ),
    );
    GoRouter.of(key.currentContext!).push('/settings');
    await tester.pumpAndSettle();
    await tester.scrollUntilVisible(find.text('Permissions'), 200);
    await tester.tap(find.text('Permissions'));
    await tester.pumpAndSettle();

    expect(find.text('Notifications'), findsOneWidget);
    expect(find.textContaining('Not allowed. Shows your reminders'), findsOne);
    expect(find.textContaining('Allowed. Lets reminders arrive'), findsOne);
    expect(
      find.textContaining('Not allowed. Lets reminders and sync'),
      findsOne,
    );
    // A button only where the permission is missing.
    expect(find.text('Allow'), findsNWidgets(2));

    platform.notificationsOn = true;
    await tester.tap(find.text('Allow').first);
    await tester.pumpAndSettle();
    expect(platform.calls, ['requestNotifications']);
    expect(find.text('Allow'), findsOneWidget);
    expect(find.textContaining('Allowed. Shows your reminders'), findsOne);
  });

  testWidgets(
    'ios_has_the_notifications_row_alone',
    (tester) async {
      final engine = FakeEngineApi()
        ..listsResult = [summary('My Tasks')]
        ..views[const ListKeyDto.myTasks()] = view(summary('My Tasks'));
      SharedPreferences.setMockInitialValues({});
      final settings = await AppSettings.load();
      final key = GlobalKey<NavigatorState>();
      await pumpVelvet(
        tester,
        engine,
        navigatorKey: key,
        permissions: Permissions(settings, FakePermissionPlatform()),
      );
      GoRouter.of(key.currentContext!).push('/settings/permissions');
      await tester.pumpAndSettle();
      expect(find.text('Notifications'), findsOneWidget);
      expect(find.text('Battery'), findsNothing);
      expect(find.text('Alarms & reminders'), findsNothing);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.iOS),
  );
}
