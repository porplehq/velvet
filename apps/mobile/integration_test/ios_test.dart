// The whole app on an iOS simulator: it starts, signs up at the server of
// SYNC_URL, syncs, and delivers a reminder. On the way it asks the host
// (tool/ci_ios.sh) for a picture of each main screen.
import 'dart:async';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_local_notifications/flutter_local_notifications.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';
import 'package:integration_test/integration_test.dart';
import 'package:path_provider/path_provider.dart';
import 'package:velvet/main.dart' as app;
import 'package:velvet/src/rust/api/types.dart';
import 'package:velvet/src/state/sync_controller.dart';
import 'package:velvet/src/ui/onboarding/welcome_screen.dart';
import 'package:velvet/src/ui/scope.dart';

import 'rig.dart';
import 'support.dart';
import 'test_log.dart';

/// Pumps frames until [check] holds: the app runs on its own, and nothing
/// settles while something spins.
Future<void> _until(
  WidgetTester tester,
  String what,
  FutureOr<bool> Function() check, {
  int seconds = 60,
}) async {
  final end = DateTime.now().add(Duration(seconds: seconds));
  while (!await check()) {
    if (DateTime.now().isAfter(end)) fail('waited $seconds s for: $what');
    await tester.pump(const Duration(milliseconds: 200));
  }
}

/// One pump is one frame: too few for a new screen and what it loads.
Future<void> _settle(WidgetTester tester) async {
  for (var i = 0; i < 15; i++) {
    await tester.pump(const Duration(milliseconds: 100));
  }
}

/// The host takes a picture of the simulator, then removes the marker.
Future<void> _picture(WidgetTester tester, String name) async {
  await _settle(tester);
  final dir = await getApplicationSupportDirectory();
  await marker('shot-$name');
  final f = File('${dir.path}/e2e-shot-$name');
  await _until(tester, 'the picture $name', () => !f.existsSync());
}

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  if (!Platform.isIOS) {
    testWidgets('the app on iOS', (_) async {}, skip: true);
    return;
  }

  loggedTestWidgets('the_app_on_ios', (tester) async {
    // Without a question, so that nothing covers the app: the reminder goes to
    // Notification Centre only.
    final plugin = FlutterLocalNotificationsPlugin();
    await plugin
        .resolvePlatformSpecificImplementation<
          IOSFlutterLocalNotificationsPlugin
        >()!
        .requestPermissions(alert: true, sound: true, provisional: true);

    unawaited(app.main());
    final welcome = find.byType(WelcomeScreen);
    await _until(tester, 'Welcome', () => welcome.evaluate().isNotEmpty);
    await _picture(tester, '1-signed-out');

    final scope = VelvetScope.of(tester.element(welcome));
    // The question comes once, on leaving Welcome: not here.
    scope.settings.askedNotifications = true;
    final version = await scope.platform.version();
    expect(version.name, isNotEmpty);

    final email = 'ios-${DateTime.now().millisecondsSinceEpoch}@example.com';
    await answerSteps(
      () => scope.accounts.signInOp(
        () => scope.signIn.signup(
          e2eServer(),
          email,
          'a long pass phrase 93',
          null,
        ),
      ),
      (c) => scope.accounts.signInOp(() => scope.signIn.continueWith(c)),
    );
    final add = find.byTooltip('Create new task');
    await _until(tester, 'Home', () => add.evaluate().isNotEmpty);

    // Through the screen.
    await tester.tap(add);
    await _settle(tester);
    await tester.enterText(find.byType(TextField).first, 'Buy oat milk');
    await _picture(tester, '2-new-task');
    await tester.tap(find.text('Save'));
    await _until(
      tester,
      'the new task',
      () => find.text('Buy oat milk').evaluate().isNotEmpty,
    );

    Future<void> addTask(String title, {WhenDto? when, bool star = false}) =>
        scope.engine.exec(
          CommandDto.addTask(
            NewTaskDto(
              list: const ListKeyDto.myTasks(),
              title: title,
              details: 'Ask about the blue one',
              starred: star,
              tags: const [],
              when: when,
            ),
          ),
        );
    WhenDto after(Duration d) =>
        WhenDto.at(DateTime.now().add(d).millisecondsSinceEpoch);
    await addTask('Call the bike shop', when: after(const Duration(days: 1)));
    await addTask('Water the plants', star: true);
    await addTask('Due now', when: after(const Duration(seconds: 15)));
    scope.sync.onLocalEdit();
    scope.views.refresh();

    await scope.sync.syncNow();
    await _until(
      tester,
      'a sync (${scope.sync.status.name})',
      () =>
          scope.sync.status == SyncStatus.idle && scope.sync.lastSynced != null,
    );
    await _picture(tester, '3-list');

    await tester.tap(find.text('Call the bike shop'));
    await _picture(tester, '4-task');
    final router = GoRouter.of(tester.element(find.byType(Scaffold).last));
    router.go('/');

    // Armed by the app's own plan, then shown by iOS.
    await _until(
      tester,
      'tomorrow\'s timer',
      () async => (await plugin.pendingNotificationRequests()).any(
        (n) => n.title == 'Call the bike shop',
      ),
    );
    await _until(
      tester,
      'the reminder',
      () async => (await plugin.getActiveNotifications()).any(
        (n) => n.title == 'Due now',
      ),
    );

    for (final (path, name) in const [
      ('/settings', '5-settings'),
      ('/settings/account', '6-account'),
    ]) {
      unawaited(router.push(path));
      await _settle(tester);
      await _picture(tester, name);
      router.go('/');
      await _settle(tester);
    }
    unawaited(router.push('/settings'));
    await _settle(tester);
    expect(find.text('Instant sync'), findsNothing);
    await tester.scrollUntilVisible(
      find.text('Open-source licenses'),
      200,
      scrollable: find.byType(Scrollable).last,
    );
    expect(find.text('${version.name} (${version.code})'), findsOneWidget);
    await _picture(tester, '7-about');

    unawaited(router.push('/settings/permissions'));
    await _settle(tester);
    expect(find.text('Battery'), findsNothing);
    // The provisional permission doesn't count, so there is a button, and iOS
    // asks. Last, because its question stays on top of the app.
    await tester.tap(find.text('Allow'));
    await _picture(tester, '8-permissions');
  }, timeout: const Timeout(Duration(minutes: 8)));
}
