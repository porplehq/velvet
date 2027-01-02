import 'package:dynamic_color/test_utils.dart';
import 'package:flutter/services.dart' show rootBundle;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:velvet/src/core/engine.dart';
import 'package:velvet/src/rust/api/types.dart';
import 'package:velvet/src/state/settings.dart';
import 'package:velvet/src/state/sync_controller.dart';
import 'package:velvet/src/ui/device_io.dart';
import 'package:velvet/src/ui/settings/settings_screen.dart';
import 'package:velvet/src/ui/theme.dart';

import '../support/fake_engine.dart';
import '../support/fake_io.dart';
import '../support/fakes.dart';
import '../support/pump_app.dart';

const _account = AccountRecord(
  email: 'me@example.com',
  clientId: 'fake-client',
  keyFormat: 2,
);

FakeEngineApi _engine() {
  final mine = summary('My Tasks', open: 0);
  return FakeEngineApi()
    ..listsResult = [mine]
    ..views[mine.key] = view(mine);
}

Future<void> _openSettings(WidgetTester tester) async {
  await tester.tap(find.byIcon(Icons.settings_outlined));
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('rust_licenses_asset_is_bundled', (tester) async {
    final text = await tester.runAsync(
      () => rootBundle.loadString('assets/licenses-rust.txt'),
    );
    expect(text, contains('Apache License'));
  });

  testWidgets('about_tiles_show_version_source_and_licenses', (tester) async {
    final io = FakeDeviceIo();
    await pumpVelvet(tester, _engine(), mode: DeviceMode.local, io: io);
    await _openSettings(tester);
    final source = find.text('Source code');
    final licenses = find.text('Open-source licenses');
    await tester.scrollUntilVisible(licenses, 200);
    expect(source, findsOneWidget);

    await tester.tap(source);
    await tester.pumpAndSettle();
    expect(io.opened, [Uri.parse('https://github.com/porplehq/velvet')]);

    final porple = find.text('A Porple Product');
    await tester.scrollUntilVisible(porple, -100);
    expect(find.text('© 2026 Porple LLC'), findsOneWidget);
    await tester.tap(porple);
    await tester.pumpAndSettle();
    expect(io.opened.last, Uri.parse('https://porple.software'));

    final privacy = find.text('Privacy policy');
    await tester.scrollUntilVisible(privacy, 200);
    await tester.tap(privacy);
    await tester.pumpAndSettle();
    expect(io.opened.last, Uri.parse('https://get.velvettasks.app/privacy'));
    await tester.scrollUntilVisible(licenses, 200);

    await tester.tap(licenses);
    await tester.pumpAndSettle();
    expect(find.byType(LicensePage), findsOneWidget);
  });

  testWidgets('about_shows_version_build_and_server', (tester) async {
    final engine = _engine()
      ..serverInfoResult = const ServerInfoDto(
        signup: 'open',
        smtp: false,
        emailConfirmation: false,
        version: '0.7.1',
        push: false,
      );
    await pumpVelvet(
      tester,
      engine,
      account: _account,
      platform: FakePlatformInfo(name: '0.7.0', code: 6),
    );
    await _openSettings(tester);
    await tester.scrollUntilVisible(find.text('Source code'), 200);
    String sub(String title) =>
        (tester
                    .widget<ListTile>(
                      find.ancestor(
                        of: find.text(title),
                        matching: find.byType(ListTile),
                      ),
                    )
                    .subtitle!
                as Text)
            .data!;
    expect(sub('Version'), '0.7.0 (6)');
    expect(sub('Build'), 'dev');
    expect(sub('Server'), '0.7.1');
    final ys = [
      for (final t in ['Version', 'Build', 'Server', 'Source code'])
        tester.getTopLeft(find.text(t)).dy,
    ];
    expect(ys, [...ys]..sort());
  });

  testWidgets('a dot and a tile say when the server version differs', (
    tester,
  ) async {
    ServerInfoDto info(String version) => ServerInfoDto(
      signup: 'open',
      smtp: false,
      emailConfirmation: false,
      version: version,
      push: false,
    );
    final engine = _engine()..serverInfoResult = info('0.7.0');
    await pumpVelvet(
      tester,
      engine,
      account: _account,
      platform: FakePlatformInfo(name: '0.7.0', code: 6),
    );
    Finder button(String tooltip) => find.byTooltip(tooltip);
    const differs = 'Settings (app and server versions differ)';
    expect(button('Settings'), findsOneWidget);

    // The server is updated; coming back to the app finds out.
    engine.serverInfoResult = info('0.7.1');
    for (final s in [
      AppLifecycleState.inactive,
      AppLifecycleState.hidden,
      AppLifecycleState.paused,
      AppLifecycleState.hidden,
      AppLifecycleState.inactive,
      AppLifecycleState.resumed,
    ]) {
      tester.binding.handleAppLifecycleStateChanged(s);
    }
    await tester.pumpAndSettle();
    expect(button(differs), findsOneWidget);
    expect(
      tester
          .widget<Badge>(
            find.descendant(of: button(differs), matching: find.byType(Badge)),
          )
          .isLabelVisible,
      isTrue,
    );
    await tester.tap(button(differs));
    await tester.pumpAndSettle();
    await tester.scrollUntilVisible(find.text('Source code'), 200);
    expect(
      find.text('The app and the server are on different versions'),
      findsOneWidget,
    );
    expect(find.text('Update the app.'), findsOneWidget);
  });

  testWidgets('about_has_no_server_tile_in_local_mode', (tester) async {
    await pumpVelvet(tester, _engine(), mode: DeviceMode.local);
    await _openSettings(tester);
    await tester.scrollUntilVisible(find.text('Source code'), 200);
    expect(find.text('Version'), findsOneWidget);
    expect(find.text('Build'), findsOneWidget);
    expect(find.text('Server'), findsNothing);
  });

  testWidgets('local_mode_shows_turn_on_sync_and_no_sync_ui', (tester) async {
    final engine = _engine();
    await pumpVelvet(tester, engine, mode: DeviceMode.local);
    await _openSettings(tester);
    expect(find.text('Turn on sync'), findsOneWidget);
    expect(find.text('Sync now'), findsNothing);
    expect(find.text('Show key'), findsNothing);
    expect(find.text('Turn off sync on this device'), findsNothing);
    expect(find.textContaining('Offline'), findsNothing);
    expect(find.textContaining('no key'), findsNothing);
    expect(engine.calls.where((c) => c.startsWith('sync')), isEmpty);
    // The rest is there in the brief's order (a tall screen builds every row).
    tester.view.physicalSize = const Size(800, 3600);
    addTearDown(tester.view.resetPhysicalSize);
    await tester.pumpAndSettle();
    final ys = [
      for (final t in [
        'Reminder time for tasks without a time',
        'Theme',
        'Open on',
        'Import Google Tasks',
        'Velvet backup',
        'Taskwarrior JSON',
        'Permissions',
      ])
        tester.getTopLeft(find.text(t)).dy,
    ];
    expect(ys, orderedEquals([...ys]..sort()));
  });

  testWidgets('synced_shows_status_last_synced_and_sync_now', (tester) async {
    final engine = _engine();
    final app = await pumpVelvet(
      tester,
      engine,
      account: _account,
      lastClientId: _account.clientId,
    );
    await _openSettings(tester);
    expect(find.text('Up to date'), findsOneWidget);
    expect(find.text('Not synced yet'), findsOneWidget);
    await tester.tap(find.text('Sync now'));
    await tester.pumpAndSettle();
    expect(engine.callsTo('syncSession'), hasLength(1));
    expect(app.sync.status, SyncStatus.idle);
    expect(find.textContaining('Last synced'), findsOneWidget);
  });

  testWidgets('offline_status_is_not_an_error', (tester) async {
    final engine = _engine();
    await pumpVelvet(
      tester,
      engine,
      account: _account,
      status: SyncStatus.offline,
    );
    await _openSettings(tester);
    expect(find.text('Offline'), findsOneWidget);
  });

  testWidgets('reminder_time_and_theme', (tester) async {
    final app = await pumpVelvet(tester, _engine());
    await _openSettings(tester);
    expect(find.text('9:00 AM'), findsOneWidget);
    await tester.tap(find.text('Reminder time for tasks without a time'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Off'));
    await tester.pumpAndSettle();
    expect(app.settings.reminderMinutes, isNull);
    expect(find.text('Off'), findsOneWidget);

    await tester.tap(find.text('Theme'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Dark'));
    await tester.pumpAndSettle();
    expect(app.settings.theme, ThemeChoice.dark);
  });

  testWidgets('the list to open on is the last one until chosen', (
    tester,
  ) async {
    final engine = _engine()
      ..listsResult = [summary('My Tasks'), summary('Errands')];
    final app = await pumpVelvet(tester, engine);
    await _openSettings(tester);
    Future<void> choose(String what) async {
      await tester.ensureVisible(find.text('Open on'));
      await tester.tap(find.text('Open on'));
      await tester.pumpAndSettle();
      await tester.tap(
        find.descendant(
          of: find.byType(SimpleDialog),
          matching: find.text(what),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text(what), findsOneWidget);
    }

    expect(find.text('Last opened list'), findsOneWidget);
    await choose('Errands');
    expect(app.settings.startList, 'list:Errands');
    await choose('Starred');
    expect(app.settings.startList, 'starred');
    await choose('Agenda');
    expect(app.settings.startList, 'agenda');
    await choose('My Tasks');
    expect(app.settings.startList, 'my');
    await choose('Last opened list');
    expect(app.settings.startList, isNull);
  });

  testWidgets('wallpaper_colors_are_off_until_turned_on', (tester) async {
    // A red wallpaper.
    DynamicColorTestingUtils.setMockDynamicColors(
      corePalette: generateCorePalette((_) => 0xFFB3261E),
    );
    final app = await pumpVelvet(tester, _engine());
    await _openSettings(tester);
    Color accent() =>
        Theme.of(tester.element(find.text('Theme'))).colorScheme.primary;
    expect(accent(), seedColor);

    final row = find.widgetWithText(SettingsTile, 'Wallpaper colors');
    await tester.tap(row);
    await tester.pumpAndSettle();
    expect(app.settings.wallpaperColors, isTrue);
    expect(accent(), isNot(seedColor));

    await tester.tap(find.descendant(of: row, matching: find.byType(Switch)));
    await tester.pumpAndSettle();
    expect(app.settings.wallpaperColors, isFalse);
    expect(accent(), seedColor);
  });

  testWidgets('no_wallpaper_colors_row_when_the_device_has_none', (
    tester,
  ) async {
    await pumpVelvet(tester, _engine());
    await _openSettings(tester);
    expect(find.text('Theme'), findsOneWidget);
    expect(find.text('Wallpaper colors'), findsNothing);
  });

  testWidgets('permissions_row_calls_hook', (tester) async {
    var taps = 0;
    await pumpVelvet(
      tester,
      _engine(),
      hooks: AppHooks(onOpenPermissions: () => taps++),
    );
    await _openSettings(tester);
    await tester.scrollUntilVisible(find.text('Permissions'), 200);
    await tester.tap(find.text('Permissions'));
    await tester.pump();
    expect(taps, 1);
  });

  testWidgets('export_shares_json', (tester) async {
    final io = FakeDeviceIo();
    final engine = _engine()
      ..execResult = const CommandOutputDto.export_('{"lists":[]}');
    await pumpVelvet(tester, engine, io: io);
    await _openSettings(tester);
    await tester.tap(find.text('Velvet backup'));
    await tester.pumpAndSettle();
    expect(engine.commands.single, const CommandDto.exportJson());
    expect(io.shared, hasLength(1));
    expect(io.shared.single.name, 'velvet-export-2026-12-04.json');
    expect(io.shared.single.json, '{"lists":[]}');
  });

  testWidgets('export_failure_shows_note', (tester) async {
    final io = FakeDeviceIo();
    final engine = _engine()..failNext = const VelvetException('storage', 'x');
    await pumpVelvet(tester, engine, io: io);
    await _openSettings(tester);
    await tester.tap(find.text('Velvet backup'));
    await tester.pumpAndSettle();
    expect(find.text("Couldn't export"), findsOneWidget);
    expect(io.shared, isEmpty);
  });

  testWidgets('export_taskwarrior_shares_json', (tester) async {
    final io = FakeDeviceIo();
    final engine = _engine()..execResult = const CommandOutputDto.export_('[]');
    await pumpVelvet(tester, engine, io: io);
    await _openSettings(tester);
    await tester.ensureVisible(
      find.text('Taskwarrior JSON', skipOffstage: false),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Taskwarrior JSON'));
    await tester.pumpAndSettle();
    expect(engine.commands.single, const CommandDto.exportTaskwarrior());
    expect(io.shared.single.name, 'velvet-taskwarrior-2026-12-04.json');
    expect(io.shared.single.json, '[]');
  });

  testWidgets('import_taskwarrior_previews_then_adds', (tester) async {
    final io = FakeDeviceIo()..picked = '[]';
    final engine = _engine()
      ..execResult = const CommandOutputDto.twPreview(
        TwImportPreviewDto(
          newTasks: 2,
          alreadyPresent: 1,
          unreadable: ['entry 3: bad'],
        ),
      );
    await pumpVelvet(tester, engine, io: io);
    await _openSettings(tester);
    await tester.tap(find.text('Import Taskwarrior JSON'));
    await tester.pumpAndSettle();
    expect(
      engine.commands.single,
      const CommandDto.previewTaskwarriorImport(json: '[]'),
    );
    expect(find.text('2 new, 1 already here, 1 unreadable'), findsOneWidget);
    await tester.tap(find.text('Import'));
    await tester.pumpAndSettle();
    expect(
      engine.commands.last,
      const CommandDto.importTaskwarrior(json: '[]'),
    );
    expect(find.text('Added 2 tasks'), findsOneWidget);
  });

  testWidgets('import_taskwarrior_with_nothing_new_disables_import', (
    tester,
  ) async {
    final io = FakeDeviceIo()..picked = '[]';
    final engine = _engine()
      ..execResult = const CommandOutputDto.twPreview(
        TwImportPreviewDto(newTasks: 0, alreadyPresent: 3, unreadable: []),
      );
    await pumpVelvet(tester, engine, io: io);
    await _openSettings(tester);
    await tester.tap(find.text('Import Taskwarrior JSON'));
    await tester.pumpAndSettle();
    expect(find.text('0 new, 3 already here, 0 unreadable'), findsOneWidget);
    final button = find.widgetWithText(TextButton, 'Import');
    expect(tester.widget<TextButton>(button).onPressed, isNull);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(engine.commands, hasLength(1));
  });

  testWidgets('import_taskwarrior_shows_the_engine_error', (tester) async {
    final io = FakeDeviceIo()..picked = '[]';
    final engine = _engine()
      ..failNext = const VelvetException(
        'update_required',
        'Update Velvet to keep syncing',
      );
    await pumpVelvet(tester, engine, io: io);
    await _openSettings(tester);
    await tester.tap(find.text('Import Taskwarrior JSON'));
    await tester.pumpAndSettle();
    expect(find.text('Update Velvet to keep syncing'), findsOneWidget);
  });

  testWidgets('import_reports_counts', (tester) async {
    final io = FakeDeviceIo()..picked = '{"items":[]}';
    final engine = _engine()
      ..execResult = const CommandOutputDto.import_(
        ImportReportDto(
          listsCreated: 1,
          tasksCreated: 2,
          tasksUpdated: 0,
          skipped: 3,
          repeats: ['A', 'B'],
        ),
      );
    await pumpVelvet(tester, engine, io: io);
    await _openSettings(tester);
    await tester.tap(find.text('Import Google Tasks'));
    await tester.pumpAndSettle();
    expect(
      engine.commands.single,
      const CommandDto.importGoogle(json: '{"items":[]}'),
    );
    expect(
      find.text(
        '1 list created, 2 tasks created, 0 tasks updated, 3 skipped\n'
        'Re-create these repeats by hand: A, B',
      ),
      findsOneWidget,
    );
  });

  test('importReportText_without_repeats_is_just_the_summary', () {
    expect(
      importReportText(
        const ImportReportDto(
          listsCreated: 1,
          tasksCreated: 2,
          tasksUpdated: 0,
          skipped: 3,
          repeats: [],
        ),
      ),
      '1 list created, 2 tasks created, 0 tasks updated, 3 skipped',
    );
  });

  testWidgets('import_cancelled_and_failed', (tester) async {
    final io = FakeDeviceIo();
    final engine = _engine();
    await pumpVelvet(tester, engine, io: io);
    await _openSettings(tester);
    await tester.tap(find.text('Import Google Tasks'));
    await tester.pumpAndSettle();
    expect(engine.commands, isEmpty); // picker backed out

    io.picked = 'not json';
    engine.failNext = const VelvetException('invalid_input', 'bad json');
    await tester.tap(find.text('Import Google Tasks'));
    await tester.pumpAndSettle();
    expect(find.text("Couldn't import that file"), findsOneWidget);
  });

  group('sync offers', () {
    Future<TestApp> openSynced(
      WidgetTester tester,
      FakeEngineApi engine, {
      SyncStatus? status,
    }) async {
      final app = await pumpVelvet(
        tester,
        engine,
        account: _account,
        lastClientId: _account.clientId,
        status: status,
      );
      await _openSettings(tester);
      return app;
    }

    testWidgets('the history-mismatch offer: Merge at once', (tester) async {
      final engine = _engine()
        ..fail('syncSession', const VelvetException('history_mismatch', 'no'));
      final app = await openSynced(tester, engine);
      await tester.tap(find.text('Sync now'));
      await tester.pumpAndSettle();
      expect(
        find.text(
          "This server's tasks don't match this device's. Choose which to "
          'keep.',
        ),
        findsOneWidget,
      );
      expect(
        find.textContaining(
          "Remove this device's tasks and use the ones from the server.",
        ),
        findsOneWidget,
      );
      // This device synced with the account before: its changes can be
      // added onto the account's history.
      expect(find.text("Add this device's changes"), findsOneWidget);
      await tester.tap(find.text('Merge'));
      await tester.pumpAndSettle();
      final join = engine.callsTo('joinSession').single;
      expect(join.args['mode'], JoinModeDto.merge);
      expect(join.server, testServer);
      expect(join.args['lastClientId'], _account.clientId);
      expect(app.sync.status, SyncStatus.idle);
      expect(find.text('Merge'), findsNothing);
    });

    testWidgets("the history-mismatch offer: the server's tasks ask first", (
      tester,
    ) async {
      final engine = _engine()
        ..fail('syncSession', const VelvetException('history_mismatch', 'no'));
      final app = await openSynced(tester, engine);
      await tester.tap(find.text('Sync now'));
      await tester.pumpAndSettle();
      await tester.tap(find.text("Use the server's tasks"));
      await tester.pumpAndSettle();
      expect(find.text('Replace the tasks on this device?'), findsOneWidget);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(engine.callsTo('joinSession'), isEmpty);
      expect(find.text("Use the server's tasks"), findsOneWidget);

      // A background sync flips the status meanwhile: the offer stays.
      await tester.tap(find.text("Use the server's tasks"));
      await tester.pumpAndSettle();
      app.sync.status = SyncStatus.syncing;
      app.sync.notifyListeners();
      await tester.pumpAndSettle();
      expect(find.text('Replace the tasks on this device?'), findsOneWidget);
      await tester.tap(find.text("Replace this device's tasks"));
      await tester.pumpAndSettle();
      expect(
        engine.callsTo('joinSession').single.args['mode'],
        JoinModeDto.keepRemote,
      );
    });

    testWidgets("the history-mismatch offer: add this device's changes", (
      tester,
    ) async {
      final engine = _engine()
        ..fail('syncSession', const VelvetException('history_mismatch', 'no'))
        ..answer(
          'rejoin',
          const RejoinDto(changed: true, applied: 1, leftOut: 0),
        );
      await openSynced(tester, engine);
      await tester.tap(find.text('Sync now'));
      await tester.pumpAndSettle();
      await tester.tap(find.text("Add this device's changes"));
      await tester.pumpAndSettle();
      expect(engine.callsTo('rejoin'), hasLength(1));
      expect(
        find.text('1 change from this device was added after the key change.'),
        findsOneWidget,
      );
    });

    testWidgets('a change left out is said even when none was added', (
      tester,
    ) async {
      final engine = _engine()
        ..fail('syncSession', const VelvetException('history_mismatch', 'no'))
        ..answer(
          'rejoin',
          const RejoinDto(changed: true, applied: 0, leftOut: 1),
        );
      await openSynced(tester, engine);
      await tester.tap(find.text('Sync now'));
      await tester.pumpAndSettle();
      await tester.tap(find.text("Add this device's changes"));
      await tester.pumpAndSettle();
      expect(
        find.text(
          "1 change from this device wasn't added: the account has a newer "
          'version, or deleted it.',
        ),
        findsOneWidget,
      );
    });

    testWidgets('an unconfirmed email offers to resend it', (tester) async {
      final engine = _engine();
      await openSynced(tester, engine, status: SyncStatus.emailUnconfirmed);
      expect(
        find.text(
          'Confirm your email to start syncing. Your tasks are safe on this '
          'device.',
        ),
        findsOneWidget,
      );
      await tester.tap(find.text('Resend the email'));
      await tester.pumpAndSettle();
      expect(engine.callsTo('verifyResend'), hasLength(1));
      expect(
        find.text('We sent a new link to ${_account.email}.'),
        findsOneWidget,
      );
    });

    testWidgets('signed out: use on this device only keeps the tasks', (
      tester,
    ) async {
      final app = await pumpVelvet(
        tester,
        _engine(),
        account: _account,
        signedIn: false,
        status: SyncStatus.signedOut,
      );
      await _openSettings(tester);
      await tester.tap(find.text('Use on this device only'));
      await tester.pumpAndSettle();
      expect(app.settings.mode, DeviceMode.local);
      expect(app.settings.account, isNull);
      expect(app.engine.callsTo('clear'), isEmpty);
      expect(find.text('Turn on sync'), findsOneWidget);
    });

    testWidgets('the moved notice shows once, on the next open', (
      tester,
    ) async {
      final app = await pumpVelvet(tester, _engine(), account: _account);
      app.settings.movedNotice = 'new.example.com';
      await _openSettings(tester);
      const text =
          'Your server moved to new.example.com. Velvet now syncs there.';
      expect(find.text(text), findsOneWidget);
      expect(app.settings.movedNotice, isNull);
      await tester.pageBack();
      await tester.pumpAndSettle();
      await _openSettings(tester);
      await tester.pump(const Duration(seconds: 10));
      await tester.pumpAndSettle();
      expect(find.text(text), findsNothing);
    });
  });

  testWidgets('turn on sync offers the three ways in', (tester) async {
    await pumpVelvet(tester, _engine());
    await _openSettings(tester);
    await tester.tap(find.text('Turn on sync'));
    await tester.pumpAndSettle();
    expect(find.text('Create account'), findsOneWidget);
    expect(find.text('Set up with a code'), findsOneWidget);
    await tester.tap(find.text('Sign in'));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('signin-password')), findsOneWidget);
  });
}
