import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:velvet/src/core/engine.dart';
import 'package:velvet/src/platform/platform_info.dart';
import 'package:velvet/src/rust/api/types.dart';
import 'package:velvet/src/state/settings.dart';
import 'package:velvet/src/state/sync_controller.dart';
import 'package:velvet/src/ui/home/sync_indicator.dart';
import 'package:velvet/src/ui/home/task_row.dart';
import 'package:velvet/src/ui/theme.dart';

import '../support/fake_engine.dart';
import '../support/fake_io.dart';
import '../support/pump_app.dart';

/// A synced device's account (signed in).
const _account = AccountRecord(
  email: 'a@example.test',
  clientId: '11111111-1111-4111-8111-111111111111',
  keyFormat: 2,
);

const _daily = RepeatRuleDto(
  freq: FreqDto.daily,
  interval: 1,
  weekdays: [],
  end: RepeatEndDto.never(),
);

FakeEngineApi _twoLists() {
  final mine = summary('My Tasks', open: 2);
  final errands = summary('Errands', open: 1);
  return FakeEngineApi()
    ..listsResult = [mine, errands]
    ..views[mine.key] = view(
      mine,
      open: [
        node(item('Buy milk', id: 'a'), [item('Oat', id: 'a1')]),
        node(item('Call mum', id: 'b')),
      ],
    )
    ..views[errands.key] = view(
      errands,
      open: [node(item('Post parcel', id: 'c', list: errands.key))],
    );
}

void main() {
  testWidgets('tabs_follow_list_order', (tester) async {
    await pumpVelvet(tester, _twoLists());
    final names = ['My Tasks', 'Errands', 'New list'];
    final xs = [
      for (final n in names) tester.getTopLeft(find.text(n).first).dx,
    ];
    expect(xs, orderedEquals([...xs]..sort()));
    expect(find.byIcon(Icons.star), findsWidgets);
    // My Tasks (first list) is selected: its tasks show, no badge on it; the
    // other tab shows its open count.
    expect(find.text('Buy milk'), findsOneWidget);
    expect(find.text('1'), findsOneWidget);
    expect(find.text('2'), findsNothing);
    // Sideways swipe moves to the next list.
    await tester.drag(find.text('Buy milk'), const Offset(-600, 0));
    await tester.pumpAndSettle();
    expect(find.text('Post parcel'), findsOneWidget);
    expect(find.text('Buy milk'), findsNothing);
  });

  testWidgets('starred_tab_shows_starred_across_lists', (tester) async {
    final engine = _twoLists()
      ..starredResult = [
        item('Star A', starred: true),
        item('Star B', starred: true, list: const ListKeyDto.named('Errands')),
      ];
    await pumpVelvet(tester, engine);
    await tester.tap(find.byIcon(Icons.star).first);
    await tester.pumpAndSettle();
    expect(find.text('Star A'), findsOneWidget);
    expect(find.text('Star B'), findsOneWidget);
    // A sort, but no menu: Starred can't be renamed or deleted.
    expect(find.byTooltip('Change sort order'), findsOneWidget);
    expect(find.byTooltip('More options'), findsNothing);
  });

  testWidgets('starred_sort_menu_sets_the_starred_sort', (tester) async {
    final engine = _twoLists()
      ..starredResult = [item('Star A', starred: true)]
      ..starredSort = SortModeDto.starredRecently;
    await pumpVelvet(tester, engine);
    await tester.tap(find.byIcon(Icons.star).first);
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Change sort order'));
    await tester.pumpAndSettle();
    // A list's choices without My order; the current one checked.
    for (final label in ['Starred recently', 'Date', 'Deadline', 'Title']) {
      expect(find.text(label), findsOneWidget, reason: label);
    }
    expect(find.text('My order'), findsNothing);
    final checked = find.ancestor(
      of: find.byIcon(Icons.check),
      matching: find.byType(Row),
    );
    expect(
      find.descendant(
        of: checked.first,
        matching: find.text('Starred recently'),
      ),
      findsOneWidget,
    );
    await tester.tap(find.text('Title'));
    await tester.pumpAndSettle();
    expect(
      engine.commands.last,
      const CommandDto.setStarredSort(sort: SortModeDto.title),
    );
    // The current choice sends nothing.
    final sent = engine.commands.length;
    await tester.tap(find.byTooltip('Change sort order'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Starred recently'));
    await tester.pumpAndSettle();
    expect(engine.commands, hasLength(sent));
  });

  testWidgets('starred_by_date_shows_the_headings', (tester) async {
    final engine = _twoLists()
      ..starredView = StarredViewDto(
        sort: SortModeDto.date,
        open: [
          node(
            item(
              'Late',
              starred: true,
              when: const WhenDto.allDay('2026-12-01'),
              overdue: true,
            ),
            const [],
            const HeadingDto.past(),
          ),
          node(
            item(
              'Now',
              starred: true,
              when: const WhenDto.allDay('2026-12-04'),
            ),
            const [],
            const HeadingDto.today(),
          ),
          node(
            item('Someday', starred: true),
            const [],
            const HeadingDto.noDate(),
          ),
        ],
      );
    await pumpVelvet(tester, engine);
    await tester.tap(find.byIcon(Icons.star).first);
    await tester.pumpAndSettle();
    final order = [
      for (final t in ['Past', 'Late', 'Today', 'Now', 'No date', 'Someday'])
        tester.getTopLeft(find.text(t).first).dy,
    ];
    expect(order, orderedEquals([...order]..sort()));
  });

  testWidgets('starred_tab_empty_state', (tester) async {
    await pumpVelvet(tester, _twoLists());
    await tester.tap(find.byIcon(Icons.star).first);
    await tester.pumpAndSettle();
    expect(find.text('No starred tasks'), findsOneWidget);
  });

  testWidgets('chips_render_view_values', (tester) async {
    final mine = summary('My Tasks', open: 3);
    final engine = FakeEngineApi()
      ..listsResult = [mine]
      ..views[mine.key] = view(
        mine,
        open: [
          node(item('Dated', when: const WhenDto.allDay('2026-12-05'))),
          node(
            item(
              'Timed repeater',
              when: WhenDto.at(
                DateTime.utc(2026, 12, 4, 14, 18).millisecondsSinceEpoch,
              ),
              repeat: _daily,
            ),
          ),
          node(item('Deadline', deadline: '2026-12-04')),
        ],
        completed: [
          item(
            'Done repeater',
            completed: true,
            completedAt: DateTime.utc(2026, 12, 3, 12).millisecondsSinceEpoch,
            repeat: _daily,
            next: const WhenDto.allDay('2026-12-09'),
          ),
        ],
      );
    await pumpVelvet(tester, engine);
    expect(find.text('Tomorrow'), findsOneWidget);
    expect(find.text('Today, 2:18 PM'), findsOneWidget);
    expect(find.text('Due today'), findsOneWidget);
    expect(find.byIcon(Icons.repeat), findsOneWidget);
    await tester.tap(find.text('Completed (1)'));
    await tester.pumpAndSettle();
    expect(find.text('Completed: Thu, Dec 3'), findsOneWidget);
    expect(find.text('Next: Wednesday'), findsOneWidget);
    expect(find.byIcon(Icons.repeat), findsNWidgets(2));
  });

  testWidgets('a_passed_deadline_is_red', (tester) async {
    final mine = summary('My Tasks');
    final engine = FakeEngineApi()
      ..listsResult = [mine]
      ..views[mine.key] = view(
        mine,
        open: [
          node(item('Passed', deadline: '2026-12-03')),
          node(item('Due', deadline: '2026-12-04')),
        ],
      );
    await pumpVelvet(tester, engine);
    final s = Theme.of(tester.element(find.text('Due today'))).colorScheme;
    final passed = tester.widget<Text>(find.text('Due yesterday'));
    expect(passed.style!.color, s.error);
    expect(passed.semanticsLabel, 'Overdue: Due yesterday');
    final due = tester.widget<Text>(find.text('Due today'));
    expect(due.style!.color, s.primary);
    expect(due.semanticsLabel, isNull);
  });

  testWidgets('completed_collapsed_by_default_and_counts', (tester) async {
    final mine = summary('My Tasks');
    final engine = FakeEngineApi()
      ..listsResult = [mine]
      ..views[mine.key] = view(
        mine,
        open: [node(item('Open one'))],
        completed: [
          item('Done 1', completed: true, completedAt: 0),
          item('Done 2', completed: true, completedAt: 0),
        ],
      );
    await pumpVelvet(tester, engine);
    expect(find.text('Completed (2)'), findsOneWidget);
    expect(find.text('Done 1'), findsNothing);
    await tester.tap(find.text('Completed (2)'));
    await tester.pumpAndSettle();
    expect(find.text('Done 1'), findsOneWidget);
    expect(find.text('Done 2'), findsOneWidget);
    await tester.tap(find.text('Completed (2)'));
    await tester.pumpAndSettle();
    expect(find.text('Done 1'), findsNothing);
  });

  testWidgets('a_long_completed_section_shows_more_on_request', (tester) async {
    final mine = summary('My Tasks');
    final engine = FakeEngineApi()
      ..listsResult = [mine]
      ..views[mine.key] = view(
        mine,
        completed: [
          for (var i = 0; i < 250; i++)
            item('Done $i', id: 'd$i', completed: true, completedAt: 0),
        ],
      );
    await pumpVelvet(tester, engine);
    await tester.tap(find.text('Completed (250)'));
    await tester.pumpAndSettle();
    expect(find.byType(TaskRow), findsNWidgets(100));

    // To the end, where the button is clear of the add button.
    final position = tester
        .state<ScrollableState>(find.byType(Scrollable).last)
        .position;
    position.jumpTo(position.maxScrollExtent);
    await tester.pumpAndSettle();
    final at = position.pixels;
    await tester.tap(find.text('Show more'));
    await tester.pumpAndSettle();
    expect(find.byType(TaskRow), findsNWidgets(250));
    expect(find.text('Show more'), findsNothing);
    // The new rows come below: what was on screen stays.
    expect(position.pixels, at);
    expect(
      find.textContaining('Completed (250)', skipOffstage: false),
      findsOneWidget,
    );
  });

  testWidgets('empty_list_shows_empty_state', (tester) async {
    final mine = summary('My Tasks');
    final engine = FakeEngineApi()
      ..listsResult = [mine]
      ..views[mine.key] = view(mine);
    await pumpVelvet(tester, engine);
    expect(find.text('No tasks yet'), findsOneWidget);
    expect(find.textContaining('Completed ('), findsNothing);
  });

  testWidgets('local_mode_has_no_sync_indicator', (tester) async {
    await pumpVelvet(tester, _twoLists(), status: SyncStatus.offline);
    // Local mode: even a stale status shows nothing. Status is forced here
    // only to prove the UI does not read it in local mode.
    expect(find.textContaining('Offline'), findsNothing);
    expect(find.textContaining('sync'), findsNothing);
    expect(find.byType(SyncIcon), findsOneWidget);
    expect(tester.getSize(find.byType(SyncIcon)), Size.zero);
  });

  testWidgets('a sync moves nothing on the screen', (tester) async {
    final app = await pumpVelvet(tester, _twoLists(), account: _account);
    Offset tabs() => tester.getTopLeft(find.byType(TabBar));
    final before = tabs();
    for (final (status, icon, tip) in [
      (SyncStatus.syncing, Icons.sync, 'Syncing…'),
      (SyncStatus.offline, Icons.cloud_off, 'Offline'),
      (
        SyncStatus.rotationInProgress,
        Icons.cloud_off,
        'Sync paused: your encryption key is being replaced.',
      ),
      (SyncStatus.idle, Icons.cloud_outlined, 'Not synced yet'),
    ]) {
      app.sync.status = status;
      app.sync.notifyListeners();
      await tester.pump();
      expect(tabs(), before, reason: '$status');
      expect(find.byIcon(icon), findsOneWidget, reason: '$status');
      expect(find.byTooltip(tip), findsOneWidget, reason: '$status');
    }
    // It sits at the top left, across from Settings.
    expect(tester.getCenter(find.byType(SyncIcon)).dx, lessThan(60));
  });

  testWidgets('tapping the sync icon syncs', (tester) async {
    final engine = _twoLists();
    await pumpVelvet(
      tester,
      engine,
      account: _account,
      lastClientId: _account.clientId,
    );
    final before = engine.callsTo('syncSession').length;
    await tester.tap(find.byTooltip('Not synced yet'));
    await tester.pumpAndSettle();
    expect(engine.callsTo('syncSession').length, before + 1);
    expect(find.byIcon(Icons.cloud_done_outlined), findsOneWidget);
    expect(find.byTooltip('Synced just now'), findsOneWidget);
  });

  testWidgets('an error stays readable, announced and leads to Settings', (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    final app = await pumpVelvet(
      tester,
      _twoLists(),
      account: _account,
      status: SyncStatus.rejected,
    );
    final text = find.textContaining('refused');
    expect(text, findsOneWidget);
    expect(
      tester.getSemantics(text),
      containsSemantics(isLiveRegion: true, hasTapAction: true),
    );
    // Trying again doesn't take the line away and put it back.
    app.sync.status = SyncStatus.syncing;
    app.sync.notifyListeners();
    await tester.pump();
    expect(text, findsOneWidget);
    app.sync.status = SyncStatus.idle;
    app.sync.notifyListeners();
    await tester.pump();
    expect(text, findsNothing);
    app.sync.status = SyncStatus.rejected;
    app.sync.notifyListeners();
    await tester.pump();
    await tester.tap(find.byIcon(Icons.error_outline).first);
    await tester.pumpAndSettle();
    expect(find.text('Settings'), findsOneWidget);
    handle.dispose();
  });

  testWidgets('a row shows its description, two lines at most', (tester) async {
    final mine = summary('My Tasks');
    final engine = FakeEngineApi()
      ..listsResult = [mine]
      ..views[mine.key] = view(
        mine,
        open: [
          node(item('Plain')),
          node(item('Noted', details: 'First line\n\nsecond line')),
          node(item('Long', details: 'word ' * 200)),
        ],
        completed: [item('Done', completed: true, details: 'Done note')],
      );
    await pumpVelvet(tester, engine);
    // Line breaks become spaces, as on the web.
    expect(find.text('First line second line'), findsOneWidget);
    final long = tester.widget<Text>(find.textContaining('word word'));
    expect(long.maxLines, 2);
    expect(long.overflow, TextOverflow.ellipsis);
    await tester.tap(find.text('Completed (1)'));
    await tester.pumpAndSettle();
    expect(find.text('Done note'), findsOneWidget);
  });

  group('the list it opens on', () {
    Future<AppSettings> stored() async {
      await Future<void>.delayed(Duration.zero);
      return AppSettings.load();
    }

    testWidgets('a list that was open is remembered', (tester) async {
      await pumpVelvet(tester, _twoLists());
      expect(find.text('Buy milk'), findsOneWidget);
      await tester.tap(find.text('Errands'));
      await tester.pumpAndSettle();
      expect((await tester.runAsync(stored))!.lastList, 'list:Errands');
      await tester.tap(find.byIcon(Icons.star).first);
      await tester.pumpAndSettle();
      expect((await tester.runAsync(stored))!.lastList, 'starred');
    });

    for (final (name, prefs, shows) in [
      ('the last list', {'lastList': 'list:Errands'}, 'Post parcel'),
      ('Starred, the last one', {'lastList': 'starred'}, 'No starred tasks'),
      (
        'a chosen list, whatever was last',
        {'lastList': 'starred', 'startList': 'list:Errands'},
        'Post parcel',
      ),
      (
        'Starred when chosen',
        {'lastList': 'list:Errands', 'startList': 'starred'},
        'No starred tasks',
      ),
      ('the first when it is gone', {'lastList': 'list:Old'}, 'Buy milk'),
      (
        'the first when the chosen one is gone',
        {'startList': 'list:Old'},
        'Buy milk',
      ),
    ]) {
      testWidgets('opens on $name', (tester) async {
        await pumpVelvet(tester, _twoLists(), prefs: prefs);
        expect(find.text(shows), findsOneWidget);
      });
    }
  });

  testWidgets('offline_indicator_is_quiet', (tester) async {
    final app = await pumpVelvet(
      tester,
      _twoLists(),
      account: _account,
      status: SyncStatus.offline,
    );
    expect(find.byTooltip('Offline'), findsOneWidget);
    app.sync.lastSynced = app.clock.now().subtract(const Duration(minutes: 5));
    app.sync.status = SyncStatus.idle;
    app.sync.notifyListeners();
    app.sync.status = SyncStatus.offline;
    app.sync.notifyListeners();
    await tester.pump();
    expect(find.byTooltip('Offline · last synced 5 min ago'), findsOneWidget);
    expect(find.byType(SnackBar), findsNothing);
    expect(find.byType(AlertDialog), findsNothing);
    expect(find.byType(Dialog), findsNothing);
  });

  testWidgets('an account status shows its words verbatim', (tester) async {
    await pumpVelvet(
      tester,
      _twoLists(),
      account: _account,
      status: SyncStatus.signedOut,
    );
    expect(
      find.text('Signed out. Sign in again to keep syncing.'),
      findsOneWidget,
    );
    expect(find.textContaining('Check Settings'), findsNothing);
  });

  testWidgets('an app that is too old says to update, and a tap opens the new '
      'version', (tester) async {
    final io = FakeDeviceIo();
    await pumpVelvet(
      tester,
      _twoLists(),
      account: _account,
      status: SyncStatus.updateRequired,
      io: io,
    );
    expect(find.textContaining('Check Settings'), findsNothing);
    await tester.tap(find.text('Update Velvet to keep syncing'));
    await tester.tap(find.byIcon(Icons.error_outline));
    await tester.pumpAndSettle();
    expect(io.opened, [releaseUrl, releaseUrl]);
  });

  test("Google Play's version updates through Play", () {
    expect(releaseUrl.host, 'github.com');
    playBuild = true;
    addTearDown(() => playBuild = false);
    expect(releaseUrl.host, 'play.google.com');
  });

  testWidgets('rejected_shows_an_error_state', (tester) async {
    await pumpVelvet(
      tester,
      _twoLists(),
      account: _account,
      status: SyncStatus.rejected,
    );
    expect(find.textContaining('refused'), findsOneWidget);
  });

  testWidgets('long_and_unicode_titles_wrap', (tester) async {
    final mine = summary('My Tasks');
    final long = 'long ' * 100;
    final engine = FakeEngineApi()
      ..listsResult = [mine]
      ..views[mine.key] = view(
        mine,
        open: [
          node(item(long.trim(), id: '1')),
          node(
            item(
              'party \u{1F389}\u{1F680} \u{1F468}‍\u{1F469}‍\u{1F467}',
              id: '2',
            ),
          ),
          node(
            item(
              'مرحبا بالعالم שלום עולם',
              id: '3',
              when: const WhenDto.allDay('2026-12-04'),
            ),
          ),
        ],
      );
    await pumpVelvet(tester, engine);
    expect(tester.takeException(), isNull);
    final h = tester.getSize(find.text(long.trim())).height;
    expect(h, greaterThan(40)); // wrapped onto several lines
    expect(find.textContaining('\u{1F389}'), findsOneWidget);
  });

  testWidgets('dark_theme_builds', (tester) async {
    final light = buildTheme(Brightness.light, null);
    final dark = buildTheme(Brightness.dark, null);
    expect(dark.brightness, Brightness.dark);
    expect(dark.useMaterial3, isTrue);
    expect(light.colorScheme.primary, isNot(dark.colorScheme.primary));
    // A dynamic scheme of the wrong brightness is ignored.
    expect(
      buildTheme(
        Brightness.dark,
        ColorScheme.fromSeed(seedColor: Colors.red),
      ).brightness,
      Brightness.dark,
    );
    // A dynamic scheme without surface tones still gets cards apart from the page.
    final flat = const ColorScheme.light(primary: Color(0xFF3355AA));
    final t = buildTheme(Brightness.light, flat);
    expect(cardColor(t.colorScheme), isNot(pageColor(t.colorScheme)));
    await pumpVelvet(tester, _twoLists(), theme: ThemeChoice.dark);
    expect(
      Theme.of(tester.element(find.text('Tasks'))).brightness,
      Brightness.dark,
    );
  });

  testWidgets('new_list_creates_and_selects_it', (tester) async {
    final engine = _twoLists();
    await pumpVelvet(tester, engine);
    await tester.tap(find.text('New list'));
    await tester.pumpAndSettle();
    expect(find.text('Create new list'), findsOneWidget);
    expect(find.text('Enter list title'), findsOneWidget);
    // Done is disabled until there is a title.
    expect(
      tester
          .widget<TextButton>(find.widgetWithText(TextButton, 'Done'))
          .onPressed,
      isNull,
    );
    await tester.enterText(find.byType(TextField), 'Garden');
    await tester.pump();
    final garden = summary('Garden');
    engine.execResult = CommandOutputDto.list(garden.key);
    engine.listsResult = [...engine.listsResult, garden];
    engine.views[garden.key] = view(
      garden,
      open: [node(item('Prune', list: garden.key))],
    );
    await tester.tap(find.widgetWithText(TextButton, 'Done'));
    await tester.pumpAndSettle();
    expect(engine.commands.single, const CommandDto.createList(name: 'Garden'));
    expect(find.text('Create new list'), findsNothing);
    expect(find.text('Prune'), findsOneWidget);
  });

  testWidgets('new_list_duplicate_name_is_an_inline_error', (tester) async {
    final engine = _twoLists();
    await pumpVelvet(tester, engine);
    await tester.tap(find.text('New list'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'Errands');
    await tester.pump();
    engine.failNext = const VelvetException('duplicate_list_name', 'x');
    await tester.tap(find.widgetWithText(TextButton, 'Done'));
    await tester.pumpAndSettle();
    expect(find.text('A list with this name already exists'), findsOneWidget);
    expect(find.text('Create new list'), findsOneWidget);
  });

  testWidgets('settings_button_opens_settings', (tester) async {
    await pumpVelvet(tester, _twoLists());
    await tester.tap(find.byTooltip('Settings'));
    await tester.pumpAndSettle();
    expect(find.widgetWithText(AppBar, 'Settings'), findsOneWidget);
  });

  testWidgets('welcome_mode_redirects_to_welcome', (tester) async {
    await pumpVelvet(tester, _twoLists(), mode: DeviceMode.welcome);
    expect(find.text('Welcome to Velvet'), findsOneWidget);
  });

  testWidgets('same_count_list_change_keeps_selection', (tester) async {
    final engine = _twoLists();
    final app = await pumpVelvet(tester, engine);
    // Select Errands (second list).
    await tester.tap(find.text('Errands'));
    await tester.pumpAndSettle();
    expect(find.text('Post parcel'), findsOneWidget);
    // Sync reorders the lists: same count, Errands now first.
    engine.listsResult = engine.listsResult.reversed.toList();
    app.views.refresh();
    await tester.pumpAndSettle();
    expect(find.text('Post parcel'), findsOneWidget);
    expect(find.text('Buy milk'), findsNothing);
    // Replace Errands by another list, same count: falls back, no stale page.
    final other = summary('Other');
    engine.views[other.key] = view(
      other,
      open: [node(item('Other task', list: other.key))],
    );
    engine.listsResult = [summary('My Tasks', open: 2), other];
    app.views.refresh();
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(find.text('Post parcel'), findsNothing);
    expect(find.text('Buy milk'), findsOneWidget);
  });

  testWidgets('swipe_past_last_list_stays_on_last_list', (tester) async {
    await pumpVelvet(tester, _twoLists());
    await tester.drag(find.text('Buy milk'), const Offset(-600, 0));
    await tester.pumpAndSettle();
    expect(find.text('Post parcel'), findsOneWidget);
    await tester.drag(find.text('Post parcel'), const Offset(-600, 0));
    await tester.pumpAndSettle();
    expect(find.text('Post parcel'), findsOneWidget);
    expect(find.text('Create new list'), findsNothing);
  });

  testWidgets('pull to refresh syncs', (tester) async {
    final engine = _twoLists();
    await pumpVelvet(
      tester,
      engine,
      account: _account,
      lastClientId: _account.clientId,
    );
    await tester.pumpAndSettle();
    final before = engine.callsTo('syncSession').length;
    await tester.fling(find.text('Buy milk'), const Offset(0, 300), 1000);
    await tester.pump();
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
    expect(engine.callsTo('syncSession').length, before + 1);
  });

  testWidgets('pull to refresh is absent on a local-only device', (
    tester,
  ) async {
    final engine = _twoLists();
    await pumpVelvet(tester, engine);
    expect(find.byType(RefreshIndicator), findsNothing);
    await tester.fling(find.text('Buy milk'), const Offset(0, 300), 1000);
    await tester.pumpAndSettle();
    expect(engine.callsTo('syncSession'), isEmpty);
  });

  for (final (name, starred) in [
    ('starred_tab_pull_to_refresh_syncs', [item('Star A', starred: true)]),
    ('starred_tab_pull_to_refresh_syncs_when_empty', <TaskItemDto>[]),
  ]) {
    testWidgets(name, (tester) async {
      final engine = _twoLists()..starredResult = starred;
      await pumpVelvet(
        tester,
        engine,
        account: _account,
        lastClientId: _account.clientId,
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byIcon(Icons.star).first);
      await tester.pumpAndSettle();
      final before = engine.callsTo('syncSession').length;
      await tester.fling(
        find.byType(RefreshIndicator),
        const Offset(0, 300),
        1000,
      );
      await tester.pump();
      await tester.pump(const Duration(seconds: 1));
      await tester.pumpAndSettle();
      expect(engine.callsTo('syncSession').length, before + 1);
    });
  }

  testWidgets('starred_tab_has_no_pull_to_refresh_when_local_only', (
    tester,
  ) async {
    await pumpVelvet(tester, _twoLists());
    await tester.tap(find.byIcon(Icons.star).first);
    await tester.pumpAndSettle();
    expect(find.byType(RefreshIndicator), findsNothing);
  });
}
