import 'dart:async';
import 'dart:ui' show Tristate;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';
import 'package:velvet/src/core/engine.dart';
import 'package:velvet/src/rust/api/types.dart';
import 'package:velvet/src/state/settings.dart';
import 'package:velvet/src/ui/task/task_detail_screen.dart';
import 'package:velvet/src/ui/task/date_fields.dart';
import 'package:velvet/src/util/repeat_presets.dart';

import '../support/fake_engine.dart';
import '../support/fake_io.dart';
import '../support/pump_app.dart';

const _daily = RepeatRuleDto(
  freq: FreqDto.daily,
  interval: 1,
  weekdays: [],
  end: RepeatEndDto.never(),
);

final _errandsKey = const ListKeyDto.named('Errands');

/// Two lists; "Buy milk" (a) has a subtask "Oat" (a1).
FakeEngineApi _setup({List<TaskItemDto> extra = const []}) {
  final mine = summary('My Tasks', open: 2);
  final errands = summary('Errands', open: 1);
  final milk = item('Buy milk', id: 'a');
  final oat = item('Oat', id: 'a1').withParent('a');
  final engine = FakeEngineApi()
    ..listsResult = [mine, errands]
    ..views[mine.key] = view(
      mine,
      open: [
        node(milk, [oat]),
        node(item('Call mum', id: 'b')),
        for (final t in extra) node(t),
      ],
    )
    ..views[errands.key] = view(
      errands,
      open: [node(item('Post parcel', id: 'c', list: errands.key))],
    );
  engine.tasks['a'] = milk;
  engine.tasks['a1'] = oat;
  engine.tasks['b'] = item('Call mum', id: 'b');
  for (final t in extra) {
    engine.tasks[t.id] = t;
  }
  return engine;
}

extension on TaskItemDto {
  TaskItemDto withParent(String parent) => TaskItemDto(
    id: id,
    title: title,
    details: details,
    list: list,
    parent: parent,
    when: when,
    overdue: overdue,
    deadline: deadline,
    starred: starred,
    tags: const [],
    completed: completed,
    completedAt: completedAt,
    repeat: repeat,
    next: next,
    repeatText: repeatText,
  );
}

Future<void> _openDetail(WidgetTester tester, String title) async {
  await tester.tap(find.text(title));
  await tester.pumpAndSettle();
}

Future<void> _back(WidgetTester tester) async {
  await tester.binding.handlePopRoute();
  await tester.pumpAndSettle();
}

List<CommandDto> _updates(FakeEngineApi e) =>
    e.commands.whereType<CommandDto_UpdateTask>().toList();

void main() {
  testWidgets('the details icon moves the focus to the details field', (
    tester,
  ) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await tester.tap(find.byTooltip('Create new task'));
    await tester.pumpAndSettle();
    final title = find.widgetWithText(TextField, 'New task');
    await tester.enterText(title, 'Pay rent');
    await tester.pump();
    await tester.tap(find.byTooltip('Add details'));
    await tester.pumpAndSettle();
    final details = tester.widget<TextField>(
      find.widgetWithText(TextField, 'Add details'),
    );
    expect(details.focusNode, isNotNull);
    expect(details.focusNode!.hasFocus, isTrue);
    final titleEditable = tester.state<EditableTextState>(
      find.descendant(of: title, matching: find.byType(EditableText)),
    );
    expect(titleEditable.widget.focusNode.hasFocus, isFalse);
  });

  testWidgets('a repeat Velvet cannot edit shows as a read-only line', (
    tester,
  ) async {
    final tw = item(
      'Water plants',
      id: 'tw',
      when: const WhenDto.allDay('2026-12-07'),
      repeatText: 'every monday',
    );
    final engine = _setup(extra: [tw]);
    await pumpVelvet(tester, engine);
    await _openDetail(tester, 'Water plants');
    expect(find.text('Repeats: every monday'), findsOneWidget);
    // Not a chip: nothing ends or edits it.
    expect(find.byTooltip('End repeating'), findsNothing);
  });

  testWidgets('add_sheet_creates_task_at_top', (tester) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await tester.tap(find.byTooltip('Create new task'));
    await tester.pumpAndSettle();
    // Save is disabled until there is a title; there is no deadline control.
    final save = find.widgetWithText(TextButton, 'Save');
    expect(tester.widget<TextButton>(save).onPressed, isNull);
    expect(find.byTooltip('Add deadline'), findsNothing);
    await tester.enterText(
      find.widgetWithText(TextField, 'New task'),
      ' Pay rent ',
    );
    await tester.pump();
    await tester.tap(find.byTooltip('Add details'));
    await tester.pumpAndSettle();
    await tester.enterText(
      find.widgetWithText(TextField, 'Add details'),
      'Flat 4',
    );
    await tester.tap(
      find.descendant(
        of: find.byType(BottomSheet),
        matching: find.byTooltip('Not starred'),
      ),
    );
    await tester.pump();
    await tester.tap(save);
    await tester.pumpAndSettle();
    final add = engine.commands.single as CommandDto_AddTask;
    expect(add.field0.list, const ListKeyDto.myTasks());
    expect(add.field0.title, 'Pay rent');
    expect(add.field0.details, 'Flat 4');
    expect(add.field0.starred, isTrue);
    expect(add.field0.parent, isNull);
    expect(add.field0.when, isNull);
    expect(add.field0.deadline, isNull);
    expect(find.text('New task'), findsNothing);
  });

  testWidgets('a long title wraps in the add sheet, and Enter saves', (
    tester,
  ) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await tester.tap(find.byTooltip('Create new task'));
    await tester.pumpAndSettle();
    final title = find.widgetWithText(TextField, 'New task');
    final oneLine = tester.getSize(title).height;
    // A pasted line break becomes a space: a title is one line of text.
    await tester.enterText(title, 'Two\r\nlines\nhere ${'long ' * 60}end');
    await tester.pump();
    final field = find.widgetWithText(
      TextField,
      'Two lines here ${'long ' * 60}end',
    );
    expect(tester.getSize(field).height, greaterThan(oneLine * 2));
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    final add = engine.commands.single as CommandDto_AddTask;
    expect(add.field0.title, 'Two lines here ${'long ' * 60}end');
  });

  testWidgets('Enter on a keyboard saves the add sheet', (tester) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await tester.tap(find.byTooltip('Create new task'));
    await tester.pumpAndSettle();
    await tester.enterText(find.widgetWithText(TextField, 'New task'), 'Typed');
    await tester.pump();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    final add = engine.commands.single as CommandDto_AddTask;
    expect(add.field0.title, 'Typed');
  });

  group('links in the opened task', () {
    const url = 'https://a.example/x';

    Future<FakeDeviceIo> open(WidgetTester tester) async {
      final io = FakeDeviceIo();
      final engine = _setup(
        extra: [
          item('Read $url today', id: 'l', details: 'Or http://b.example. Ok'),
        ],
      );
      await pumpVelvet(tester, engine, io: io);
      await _openDetail(tester, 'Read $url today');
      return io;
    }

    /// The screen position of the character at [offset] in [field].
    Offset at(WidgetTester tester, Finder field, int offset) {
      final editable = tester
          .state<EditableTextState>(
            find.descendant(of: field, matching: find.byType(EditableText)),
          )
          .renderEditable;
      final caret = editable.getLocalRectForCaret(TextPosition(offset: offset));
      return editable.localToGlobal(caret.center);
    }

    bool editing(WidgetTester tester) => tester
        .stateList<EditableTextState>(find.byType(EditableText))
        .any((s) => s.widget.focusNode.hasFocus);

    testWidgets('a tap on a link opens it and edits nothing', (tester) async {
      final io = await open(tester);
      final title = find.byType(TextField).first;
      final details = find.byType(TextField).at(1);
      await tester.tapAt(at(tester, title, 12));
      await tester.pumpAndSettle();
      expect(io.opened, [Uri.parse(url)]);
      expect(editing(tester), isFalse);
      await tester.tapAt(at(tester, details, 8));
      await tester.pumpAndSettle();
      expect(io.opened.last, Uri.parse('http://b.example'));
      expect(editing(tester), isFalse);
    });

    testWidgets('a tap beside it edits, and then one on it does too', (
      tester,
    ) async {
      final io = await open(tester);
      final title = find.byType(TextField).first;
      await tester.tapAt(at(tester, title, 2));
      await tester.pumpAndSettle();
      expect(editing(tester), isTrue);
      // The keyboard is up for it.
      expect(tester.testTextInput.isVisible, isTrue);
      await tester.pump(const Duration(seconds: 1)); // not a double tap
      await tester.tapAt(at(tester, title, 12));
      await tester.pumpAndSettle();
      expect(io.opened, isEmpty);
      expect(editing(tester), isTrue);
    });

    testWidgets('a row in the list has no links', (tester) async {
      final io = FakeDeviceIo();
      final engine = _setup(extra: [item(url, id: 'l')]);
      await pumpVelvet(tester, engine, io: io);
      await tester.tap(find.text(url));
      await tester.pumpAndSettle();
      expect(io.opened, isEmpty);
      expect(find.byType(TaskDetailScreen), findsOneWidget);
    });
  });

  testWidgets('adding on Starred offers the lists', (tester) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    // Not on a list's own tab.
    await tester.tap(find.byTooltip('Create new task'));
    await tester.pumpAndSettle();
    final sheet = find.byType(BottomSheet);
    Finder inSheet(String t) =>
        find.descendant(of: sheet.last, matching: find.text(t));
    expect(inSheet('My Tasks'), findsNothing);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();

    await tester.tap(find.byIcon(Icons.star).first);
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Create new task'));
    await tester.pumpAndSettle();
    await tester.enterText(find.widgetWithText(TextField, 'New task'), 'Pin');
    await tester.pump();
    await tester.tap(inSheet('My Tasks'));
    await tester.pumpAndSettle();
    await tester.tap(inSheet('Errands'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(TextButton, 'Save'));
    await tester.pumpAndSettle();
    final add = engine.commands.single as CommandDto_AddTask;
    expect(add.field0.list, _errandsKey);
    expect(add.field0.starred, isTrue);
  });

  testWidgets('add_sheet_date_chip_and_next_whole_hour', (tester) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await tester.tap(find.byTooltip('Create new task'));
    await tester.pumpAndSettle();
    await tester.enterText(find.widgetWithText(TextField, 'New task'), 'Call');
    await tester.pump();
    await tester.tap(find.byTooltip('Set date/time'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Set time'));
    await tester.pumpAndSettle();
    // Now is 10:00 UTC, so the picker starts at the next whole hour.
    expect(find.text('Select time'), findsOneWidget);
    await tester.tap(find.text('OK'));
    await tester.pumpAndSettle();
    expect(find.text('11:00 AM'), findsOneWidget);
    await tester.tap(find.text('Done'));
    await tester.pumpAndSettle();
    expect(find.text('Today, 11:00 AM'), findsOneWidget);
    await tester.tap(find.widgetWithText(TextButton, 'Save'));
    await tester.pumpAndSettle();
    final add = engine.commands.single as CommandDto_AddTask;
    expect(
      add.field0.when,
      WhenDto.at(DateTime.utc(2026, 12, 4, 11).millisecondsSinceEpoch),
    );
  });

  testWidgets('date_dialog_picks_a_day_in_the_next_month', (tester) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await tester.tap(find.byTooltip('Create new task'));
    await tester.pumpAndSettle();
    await tester.enterText(find.widgetWithText(TextField, 'New task'), 'Call');
    await tester.pump();
    await tester.tap(find.byTooltip('Set date/time'));
    await tester.pumpAndSettle();
    expect(find.text('December 2026'), findsOneWidget);
    await tester.tap(find.byTooltip('Next month'));
    await tester.pumpAndSettle();
    expect(find.text('January 2027'), findsOneWidget);
    await tester.tap(find.text('15'));
    await tester.ensureVisible(find.text('Done'));
    await tester.tap(find.text('Done'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(TextButton, 'Save'));
    await tester.pumpAndSettle();
    final add = engine.commands.single as CommandDto_AddTask;
    expect(add.field0.when, const WhenDto.allDay('2027-01-15'));
  });

  Future<void> openDateDialog(WidgetTester tester) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await tester.tap(find.byTooltip('Create new task'));
    await tester.pumpAndSettle();
    await tester.enterText(find.widgetWithText(TextField, 'New task'), 'Call');
    await tester.pump();
    await tester.tap(find.byTooltip('Set date/time'));
    await tester.pumpAndSettle();
  }

  Future<void> months(WidgetTester tester, String tip, int n) async {
    for (var i = 0; i < n; i++) {
      await tester.tap(find.byTooltip(tip));
      await tester.pump();
    }
    await tester.pumpAndSettle();
  }

  testWidgets('date_dialog_day_semantics_and_selection_survive_nav', (
    tester,
  ) async {
    final handle = tester.ensureSemantics();
    await openDateDialog(tester);
    final dec4 = find.bySemanticsLabel('Friday, December 4, 2026');
    expect(
      tester.getSemantics(dec4),
      matchesSemantics(
        label: 'Friday, December 4, 2026',
        isButton: true,
        isSelected: true,
        isEnabled: true,
        hasEnabledState: true,
        hasSelectedState: true,
        hasTapAction: true,
      ),
    );
    await months(tester, 'Next month', 1);
    expect(find.bySemanticsLabel('Monday, January 4, 2027'), findsOneWidget);
    expect(
      tester.getSemantics(find.bySemanticsLabel('Monday, January 4, 2027')),
      isNot(matchesSemantics(isSelected: true, hasSelectedState: true)),
    );
    await months(tester, 'Previous month', 1);
    expect(
      tester.getSemantics(dec4),
      matchesSemantics(
        label: 'Friday, December 4, 2026',
        isButton: true,
        isSelected: true,
        isEnabled: true,
        hasEnabledState: true,
        hasSelectedState: true,
        hasTapAction: true,
      ),
    );
    handle.dispose();
  });

  testWidgets('date_dialog_month_layouts', (tester) async {
    await openDateDialog(tester);
    Finder day(String n) =>
        find.descendant(of: find.byType(Dialog), matching: find.text(n));
    // Aug 2027 starts on a Sunday: day 1 sits in the first column.
    await months(tester, 'Next month', 8);
    expect(find.text('August 2027'), findsOneWidget);
    expect(tester.getCenter(day('1')).dx, tester.getCenter(day('8')).dx);
    expect(
      tester.getCenter(day('1')).dx,
      lessThan(tester.getCenter(day('2')).dx),
    );
    // Day 1 sits under the leftmost "S" (Sunday) header, and the 31 days
    // fill exactly 5 rows.
    final sundayX = find
        .descendant(of: find.byType(Dialog), matching: find.text('S'))
        .evaluate()
        .map((e) => tester.getCenter(find.byWidget(e.widget)).dx)
        .reduce((a, b) => a < b ? a : b);
    expect(tester.getCenter(day('1')).dx, closeTo(sundayX, 1));
    final rowYs = {
      for (var d = 1; d <= 31; d++) tester.getCenter(day('$d')).dy.round(),
    };
    expect(rowYs, hasLength(5));
    // May 2026 needs six rows (Fri the 1st, 31 days).
    await months(tester, 'Previous month', 15);
    expect(find.text('May 2026'), findsOneWidget);
    expect(
      tester.getCenter(day('31')).dy - tester.getCenter(day('1')).dy,
      closeTo(5 * 40, 1),
    );
    // Feb 2028 has 29 days.
    await months(tester, 'Next month', 21);
    expect(find.text('February 2028'), findsOneWidget);
    expect(day('29'), findsOneWidget);
    expect(day('30'), findsNothing);
  });

  testWidgets('add_sheet_discards_draft_after_confirm', (tester) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await tester.tap(find.byTooltip('Create new task'));
    await tester.pumpAndSettle();
    await tester.enterText(find.widgetWithText(TextField, 'New task'), 'Draft');
    await tester.pump();
    // Tapping outside the sheet asks first.
    await tester.tapAt(const Offset(400, 20));
    await tester.pumpAndSettle();
    expect(find.text('Discard current task?'), findsOneWidget);
    expect(
      find.text('Are you sure that you want to discard the current draft?'),
      findsOneWidget,
    );
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(find.widgetWithText(TextField, 'Draft'), findsOneWidget);
    await tester.tapAt(const Offset(400, 20));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Discard'));
    await tester.pumpAndSettle();
    expect(find.widgetWithText(TextField, 'Draft'), findsNothing);
    expect(engine.commands, isEmpty);
  });

  testWidgets('add_sheet_without_draft_closes_on_tap_outside', (tester) async {
    await pumpVelvet(tester, _setup());
    await tester.tap(find.byTooltip('Create new task'));
    await tester.pumpAndSettle();
    await tester.tapAt(const Offset(400, 20));
    await tester.pumpAndSettle();
    expect(find.text('Discard current task?'), findsNothing);
    expect(find.widgetWithText(TextField, 'New task'), findsNothing);
  });

  testWidgets('add_on_starred_tab_adds_starred_to_default_list', (
    tester,
  ) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await tester.tap(find.byIcon(Icons.star).first);
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Create new task'));
    await tester.pumpAndSettle();
    await tester.enterText(find.widgetWithText(TextField, 'New task'), 'Pin');
    await tester.pump();
    await tester.tap(find.widgetWithText(TextButton, 'Save'));
    await tester.pumpAndSettle();
    final add = engine.commands.single as CommandDto_AddTask;
    expect(add.field0.list, const ListKeyDto.myTasks());
    expect(add.field0.starred, isTrue);
  });

  testWidgets('add_failure_keeps_the_sheet_and_reports', (tester) async {
    final engine = _setup()..failNextRaw = StateError('boom');
    await pumpVelvet(tester, engine);
    await tester.tap(find.byTooltip('Create new task'));
    await tester.pumpAndSettle();
    await tester.enterText(find.widgetWithText(TextField, 'New task'), 'Pay');
    await tester.pump();
    await tester.tap(find.widgetWithText(TextButton, 'Save'));
    await tester.pumpAndSettle();
    expect(find.text('Couldn\'t add the task'), findsOneWidget);
    // Not stuck: Save works again.
    await tester.tap(find.widgetWithText(TextButton, 'Save'));
    await tester.pumpAndSettle();
    expect(engine.commands.whereType<CommandDto_AddTask>(), hasLength(2));
    expect(find.text('Couldn\'t add the task'), findsNothing);
  });

  testWidgets('checkbox_completes_with_undo_snackbar', (tester) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await tester.tap(find.byIcon(Icons.radio_button_unchecked).first);
    await tester.pump();
    await tester.pump();
    expect(engine.commands.single, const CommandDto.complete(id: 'a'));
    // Buy milk and its open subtask.
    expect(find.text('2 tasks completed'), findsOneWidget);
    await tester.pump(const Duration(milliseconds: 500));
    await tester.tap(find.text('Undo'));
    await tester.pump();
    expect(engine.commands.last, const CommandDto.undo());
    expect(engine.commands, hasLength(2));
    await tester.pumpAndSettle();
  });

  testWidgets('completing_counts_open_subtasks_the_list_does_not_show', (
    tester,
  ) async {
    final mine = summary('My Tasks', open: 1);
    final milk = item('Buy milk', id: 'a');
    final oat = item('Oat', id: 'a1').withParent('a');
    // Oat is shown; a waiting subtask and one in another list are not, but
    // completing Buy milk completes them too.
    final engine = FakeEngineApi()
      ..listsResult = [mine]
      ..views[mine.key] = view(
        mine,
        open: [
          node(milk, [oat], null, 3),
        ],
      );
    engine.tasks['a'] = milk;
    engine.tasks['a1'] = oat;
    await pumpVelvet(tester, engine);
    await tester.tap(find.byIcon(Icons.radio_button_unchecked).first);
    await tester.pump();
    await tester.pump();
    expect(engine.commands.single, const CommandDto.complete(id: 'a'));
    expect(find.text('4 tasks completed'), findsOneWidget);
    await tester.pumpAndSettle(const Duration(seconds: 6));
  });

  testWidgets('snackbar_goes_after_five_seconds', (tester) async {
    await pumpVelvet(tester, _setup());
    await tester.tap(find.byIcon(Icons.radio_button_unchecked).first);
    await tester.pump();
    await tester.pump();
    expect(find.text('2 tasks completed'), findsOneWidget);
    // Let it slide in first: the five seconds count from there.
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pump(const Duration(milliseconds: 4200));
    expect(find.text('2 tasks completed'), findsOneWidget);
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
    expect(find.text('2 tasks completed'), findsNothing);
  });

  testWidgets('completed_tick_sends_uncomplete', (tester) async {
    final mine = summary('My Tasks');
    final engine = FakeEngineApi()
      ..listsResult = [mine]
      ..views[mine.key] = view(
        mine,
        completed: [
          item('Done thing', id: 'd', completed: true, completedAt: 0),
        ],
      );
    await pumpVelvet(tester, engine);
    await tester.tap(find.text('Completed (1)'));
    await tester.pumpAndSettle();
    await tester.tap(find.byIcon(Icons.check));
    await tester.pumpAndSettle();
    expect(engine.commands.single, const CommandDto.uncomplete(id: 'd'));
  });

  testWidgets('failed_complete_does_not_stick', (tester) async {
    final engine = _setup()..failNextRaw = StateError('boom');
    await pumpVelvet(tester, engine);
    await tester.tap(find.byIcon(Icons.radio_button_unchecked).first);
    await tester.pump();
    await tester.pump();
    expect(find.text('Couldn\'t complete the task'), findsOneWidget);
    await tester.pumpAndSettle(const Duration(seconds: 5));
    await tester.tap(find.byIcon(Icons.radio_button_unchecked).first);
    await tester.pump();
    expect(engine.commands, hasLength(2));
    await tester.pumpAndSettle(const Duration(seconds: 5));
  });

  testWidgets('star_button_updates_only_the_star', (tester) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await tester.tap(find.byTooltip('Not starred').first);
    await tester.pumpAndSettle();
    final u = engine.commands.single as CommandDto_UpdateTask;
    expect(u.id, 'a');
    expect(u.patch.starred, isTrue);
    expect(u.patch.title, isNull);
    expect(u.patch.when, const PatchWhen.keep());
  });

  testWidgets('sideways_swipe_switches_tabs_not_complete', (tester) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await tester.drag(find.text('Buy milk'), const Offset(-600, 0));
    await tester.pumpAndSettle();
    expect(find.text('Post parcel'), findsOneWidget);
    expect(find.text('Buy milk'), findsNothing);
    expect(engine.commands.whereType<CommandDto_Complete>(), isEmpty);
    expect(engine.commands, isEmpty);
  });

  testWidgets('pausing_the_app_saves_the_draft', (tester) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await _openDetail(tester, 'Call mum');
    await tester.enterText(
      find.widgetWithText(TextField, 'Call mum'),
      'Call dad',
    );
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
    await tester.pumpAndSettle();
    final u = _updates(engine).single as CommandDto_UpdateTask;
    expect(u.id, 'b');
    expect(u.patch.title, 'Call dad');
    // Leaving afterwards does not send the same edit again.
    await _back(tester);
    expect(_updates(engine), hasLength(1));
  });

  testWidgets('a_notification_opening_another_task_keeps_the_edit', (
    tester,
  ) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await _openDetail(tester, 'Call mum');
    await tester.enterText(
      find.widgetWithText(TextField, 'Call mum'),
      'Call dad',
    );
    // What main.dart's openTask does for a tapped notification.
    final router = GoRouter.of(tester.element(find.byType(TaskDetailScreen)));
    router.go('/');
    router.push('/task/a');
    await tester.pumpAndSettle();
    final u = _updates(engine).single as CommandDto_UpdateTask;
    expect(u.id, 'b');
    expect(u.patch.title, 'Call dad');
  });

  testWidgets('back_saves_and_empty_title_keeps_previous', (tester) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await _openDetail(tester, 'Call mum');
    await tester.enterText(
      find.widgetWithText(TextField, 'Add details'),
      'at six',
    );
    await tester.enterText(find.widgetWithText(TextField, 'Call mum'), '');
    await _back(tester);
    final u = _updates(engine).single as CommandDto_UpdateTask;
    expect(u.id, 'b');
    expect(u.patch.details, 'at six');
    expect(u.patch.title, isNull);
    expect(u.patch.when, const PatchWhen.keep());
    expect(u.patch.deadline, const PatchDate.keep());
    expect(u.patch.repeat, const PatchRepeat.keep());
    expect(u.patch.starred, isNull);
    // Back on the list.
    expect(find.text('Create new task'), findsNothing);
    expect(find.byTooltip('Create new task'), findsOneWidget);
  });

  testWidgets('app_bar_back_saves_a_changed_title', (tester) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await _openDetail(tester, 'Call mum');
    await tester.enterText(
      find.widgetWithText(TextField, 'Call mum'),
      'Call dad',
    );
    await tester.tap(find.byType(BackButton));
    await tester.pumpAndSettle();
    final u = _updates(engine).single as CommandDto_UpdateTask;
    expect(u.patch.title, 'Call dad');
  });

  testWidgets('back_without_changes_sends_nothing', (tester) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await _openDetail(tester, 'Call mum');
    await _back(tester);
    expect(engine.commands, isEmpty);
    expect(find.byTooltip('Create new task'), findsOneWidget);
  });

  testWidgets('failed_save_stays_then_second_back_discards', (tester) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await _openDetail(tester, 'Call mum');
    await tester.enterText(find.widgetWithText(TextField, 'Add details'), 'x');
    engine.failNextRaw = StateError('boom');
    await _back(tester);
    expect(find.byTooltip('Create new task'), findsNothing);
    expect(find.textContaining('Couldn\'t save changes'), findsOneWidget);
    await _back(tester);
    expect(find.byTooltip('Create new task'), findsOneWidget);
  });

  testWidgets('repeat_dialog_shows_core_refusal', (tester) async {
    final engine = _setup()
      ..checkRepeatError = const VelvetException(
        'invalid_input',
        'a repeating task can\'t have a deadline',
      );
    await pumpVelvet(tester, engine);
    await _openDetail(tester, 'Call mum');
    await tester.tap(find.text('Add date/time'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Repeat'));
    await tester.pumpAndSettle();
    expect(find.text('Repeats'), findsOneWidget);
    await tester.tap(find.text('Done'));
    await tester.pumpAndSettle();
    // The page stays open with the core's message inline.
    expect(find.text('Repeats'), findsOneWidget);
    expect(
      find.text('A repeating task can\'t have a deadline.'),
      findsOneWidget,
    );
    expect(engine.calls.where((c) => c == 'checkRepeat'), hasLength(1));
    // Back returns to the date dialog without discarding it.
    await tester.tap(find.byType(BackButton));
    await tester.pumpAndSettle();
    expect(find.text('Set time'), findsOneWidget);
    expect(find.text('Cancel'), findsOneWidget);
  });

  testWidgets('repeat_done_returns_rule_and_saves_on_back', (tester) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await _openDetail(tester, 'Call mum');
    await tester.tap(find.text('Add date/time'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Repeat'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Done'));
    await tester.pumpAndSettle();
    // Repeats page closed; the date dialog shows the rule. 2026-12-04 is a
    // Friday: a new rule is weekly on that day.
    expect(find.text('Weekly on Friday'), findsOneWidget);
    await tester.tap(find.text('Done'));
    await tester.pumpAndSettle();
    // A repeating task has no deadline row and no subtasks.
    expect(find.text('Add deadline'), findsNothing);
    expect(find.text('Add subtasks'), findsNothing);
    expect(find.byTooltip('End repeating'), findsOneWidget);
    await _back(tester);
    final u = _updates(engine).single as CommandDto_UpdateTask;
    expect(u.patch.when, const PatchWhen.set_(WhenDto.allDay('2026-12-04')));
    final rep = (u.patch.repeat as PatchRepeat_Set).field0;
    expect(rep.freq, FreqDto.weekly);
    expect(rep.weekdays, [WeekdayDto.fri]);
  });

  testWidgets('end_repeating_clears_the_repeat', (tester) async {
    final t = item(
      'Water plants',
      id: 'w',
      when: const WhenDto.allDay('2026-12-04'),
      repeat: _daily,
    );
    final engine = _setup(extra: [t]);
    await pumpVelvet(tester, engine);
    await _openDetail(tester, 'Water plants');
    expect(find.text('Daily'), findsOneWidget);
    expect(find.text('Add deadline'), findsNothing);
    await tester.tap(find.byTooltip('End repeating'));
    await tester.pumpAndSettle();
    expect(find.text('Add deadline'), findsOneWidget);
    await _back(tester);
    final u = _updates(engine).single as CommandDto_UpdateTask;
    expect(u.patch.repeat, const PatchRepeat.clear());
    expect(u.patch.when, const PatchWhen.keep());
  });

  group('repeats_page_defaults', () {
    Future<void> openFresh(WidgetTester tester) async {
      final engine = _setup();
      await pumpVelvet(tester, engine);
      await _openDetail(tester, 'Call mum');
      await tester.tap(find.text('Add date/time'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Repeat'));
      await tester.pumpAndSettle();
    }

    Future<void> openExistingDaily(WidgetTester tester) async {
      final t = item(
        'Water plants',
        id: 'w',
        when: const WhenDto.allDay('2026-12-04'),
        repeat: _daily,
      );
      await pumpVelvet(tester, _setup(extra: [t]));
      await _openDetail(tester, 'Water plants');
      await tester.tap(find.text('Daily'));
      await tester.pumpAndSettle();
      await tester.tap(
        find.descendant(of: find.byType(Dialog), matching: find.text('Daily')),
      );
      await tester.pumpAndSettle();
    }

    bool selected(WidgetTester tester, String day) {
      final d = tester.getSemantics(find.bySemanticsLabel(day));
      return d.getSemanticsData().flagsCollection.isSelected == Tristate.isTrue;
    }

    Future<void> pickStart(WidgetTester tester, String day) async {
      await tester.tap(find.byKey(const Key('repeat-start')));
      await tester.pumpAndSettle();
      await tester.tap(find.text(day));
      await tester.tap(find.text('OK'));
      await tester.pumpAndSettle();
    }

    for (final scale in [1.3, 2.0]) {
      for (final freq in ['week', 'month']) {
        testWidgets('repeats_page_fits_at_text_scale_${scale}_$freq', (
          tester,
        ) async {
          addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
          // The page is opened at normal size (the date dialog it comes from
          // is not under test), then scaled.
          await openFresh(tester);
          tester.platformDispatcher.textScaleFactorTestValue = scale;
          await tester.pumpAndSettle();
          if (freq == 'month') {
            await tester.tap(find.byKey(const Key('repeat-freq')));
            await tester.pumpAndSettle();
            await tester.tap(find.text('month').last);
            await tester.pumpAndSettle();
          }
          // No overflow errors.
          final ex = tester.takeException();
          expect(ex, isNull);
          // "After" stays on one line, like "Never" (a narrower label box
          // would wrap it mid-word).
          expect(
            tester.getSize(find.text('After')).height,
            tester.getSize(find.text('Never')).height,
          );
          // The number fields are tall enough for their (scaled) digits.
          final field = tester.getSize(
            find.byKey(const Key('repeat-interval')),
          );
          final digits = tester.getSize(
            find.descendant(
              of: find.byKey(const Key('repeat-interval')),
              matching: find.byType(EditableText),
            ),
          );
          expect(field.height, greaterThanOrEqualTo(digits.height + 16));
        });
      }
    }

    testWidgets('existing_daily_rule_shows_day_and_no_weekdays', (
      tester,
    ) async {
      await openExistingDaily(tester);
      expect(find.text('Repeats'), findsOneWidget);
      expect(find.text('day'), findsOneWidget);
      expect(find.bySemanticsLabel('Friday'), findsNothing);
    });

    testWidgets('fresh_rule_preselects_the_start_weekday', (tester) async {
      final handle = tester.ensureSemantics();
      await openFresh(tester);
      expect(find.text('week'), findsOneWidget);
      expect(selected(tester, 'Friday'), isTrue);
      expect(selected(tester, 'Monday'), isFalse);
      handle.dispose();
    });

    testWidgets('daily_to_weekly_preselects_the_start_weekday', (tester) async {
      final handle = tester.ensureSemantics();
      await openExistingDaily(tester);
      await tester.tap(find.byKey(const Key('repeat-freq')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('week').last);
      await tester.pumpAndSettle();
      expect(selected(tester, 'Friday'), isTrue);
      expect(selected(tester, 'Sunday'), isFalse);
      handle.dispose();
    });

    testWidgets('changing_starts_carries_untouched_values', (tester) async {
      final handle = tester.ensureSemantics();
      await openFresh(tester);
      expect(find.text('Mar 4, 2027'), findsOneWidget);
      await pickStart(tester, '12');
      expect(find.text('December 12'), findsOneWidget);
      expect(selected(tester, 'Saturday'), isTrue);
      expect(selected(tester, 'Friday'), isFalse);
      expect(find.text('Mar 12, 2027'), findsOneWidget);
      handle.dispose();
    });

    testWidgets('changing_starts_keeps_touched_values', (tester) async {
      final handle = tester.ensureSemantics();
      await openFresh(tester);
      // Add Monday: the weekdays are no longer just the preselection.
      await tester.tap(find.bySemanticsLabel('Monday'));
      await tester.pump();
      // Edit the end date.
      await tester.tap(find.byKey(const Key('repeat-end-on')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('20'));
      await tester.tap(find.text('OK'));
      await tester.pumpAndSettle();
      expect(find.text('Mar 20, 2027'), findsOneWidget);
      await pickStart(tester, '12');
      expect(selected(tester, 'Friday'), isTrue);
      expect(selected(tester, 'Monday'), isTrue);
      expect(selected(tester, 'Saturday'), isFalse);
      expect(find.text('Mar 20, 2027'), findsOneWidget);
      handle.dispose();
    });

    testWidgets('monthly_rows_select_on_tap_with_visible_text', (tester) async {
      final handle = tester.ensureSemantics();
      await openFresh(tester);
      await tester.tap(find.byKey(const Key('repeat-freq')));
      await tester.pumpAndSettle();
      await tester.tap(find.text('month').last);
      await tester.pumpAndSettle();
      expect(find.bySemanticsLabel('Monthly on day 4'), findsOneWidget);
      expect(
        find.bySemanticsLabel('Monthly on the 1st Friday'),
        findsOneWidget,
      );
      // Tapping the box (not the radio) selects its row.
      await tester.tap(find.text('the 1st Friday'));
      await tester.pump();
      final group = tester.widget<RadioGroup<MonthlyKind>>(
        find.byType(RadioGroup<MonthlyKind>),
      );
      expect(group.groupValue, MonthlyKind.nth);
      handle.dispose();
    });
  });

  testWidgets('subtask_add_and_no_repeat_on_subtask', (tester) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await _openDetail(tester, 'Buy milk');
    expect(find.text('Oat'), findsOneWidget);
    await tester.tap(find.text('Add subtasks'));
    await tester.pumpAndSettle();
    await tester.enterText(find.widgetWithText(TextField, 'New task'), 'Soy');
    await tester.pump();
    // A subtask's date dialog cannot repeat.
    await tester.tap(find.byTooltip('Set date/time'));
    await tester.pumpAndSettle();
    expect(
      tester.widget<ListTile>(find.widgetWithText(ListTile, 'Repeat')).enabled,
      isFalse,
    );
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(TextButton, 'Save'));
    await tester.pumpAndSettle();
    final add = engine.commands.single as CommandDto_AddTask;
    expect(add.field0.parent, 'a');
    expect(add.field0.title, 'Soy');
    expect(add.field0.list, const ListKeyDto.myTasks());

    // The subtask's own screen: no subtasks, repeat disabled, no list change.
    await _back(tester);
    await _openDetail(tester, 'Oat');
    expect(find.text('Add subtasks'), findsNothing);
    await tester.tap(find.text('Add date/time'));
    await tester.pumpAndSettle();
    expect(
      tester.widget<ListTile>(find.widgetWithText(ListTile, 'Repeat')).enabled,
      isFalse,
    );
  });

  testWidgets('date_dialog_says_why_repeat_is_blocked', (tester) async {
    final engine = _setup(
      extra: [item('Pay rent', id: 'd', deadline: '2026-12-20')],
    );
    await pumpVelvet(tester, engine);
    Future<void> check(String task, String reason) async {
      await _openDetail(tester, task);
      await tester.tap(
        find.byTooltip('Set date/time').evaluate().isNotEmpty
            ? find.byTooltip('Set date/time')
            : find.text('Add date/time'),
      );
      await tester.pumpAndSettle();
      final tile = find.widgetWithText(ListTile, 'Repeat');
      expect(tester.widget<ListTile>(tile).enabled, isFalse);
      expect(find.text(reason), findsOneWidget);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      await _back(tester);
    }

    // A task with an open subtask.
    await check('Buy milk', 'Tasks with subtasks can\'t repeat.');
    // A task with a deadline.
    await check('Pay rent', 'Remove the deadline to repeat this task.');
  });

  testWidgets('keep_reminding_starts_at_the_last_interval', (tester) async {
    final engine = _setup();
    final rig = await pumpVelvet(tester, engine);
    Future<void> add(String title) async {
      await tester.tap(find.byTooltip('Create new task'));
      await tester.pumpAndSettle();
      await tester.enterText(find.widgetWithText(TextField, 'New task'), title);
      await tester.tap(find.byTooltip('Set date/time'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Keep reminding'));
      await tester.pumpAndSettle();
    }

    Future<int?> save() async {
      await tester.tap(find.text('Done'));
      await tester.pumpAndSettle();
      await tester.tap(find.widgetWithText(TextButton, 'Save'));
      await tester.pumpAndSettle();
      return (engine.commands.last as CommandDto_AddTask).field0.nag;
    }

    await add('Pills');
    expect(find.text('Every 15 min'), findsOneWidget);
    await tester.tap(find.text('Every 15 min'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Every hour'));
    await tester.pumpAndSettle();
    expect(await save(), 60);
    expect(rig.settings.lastNag, 60);

    // The next one starts there; × turns it off again.
    await add('Water');
    expect(find.text('Every hour'), findsOneWidget);
    await tester.tap(find.byTooltip('Stop reminding'));
    await tester.pumpAndSettle();
    expect(await save(), isNull);
  });

  testWidgets('keep_reminding_says_when_date_only_reminders_are_off', (
    tester,
  ) async {
    final rig = await pumpVelvet(tester, _setup());
    rig.settings.reminderMinutes = null;
    await tester.tap(find.byTooltip('Create new task'));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Set date/time'));
    await tester.pumpAndSettle();
    final note = find.textContaining('off in Settings');
    expect(note, findsNothing);
    await tester.tap(find.text('Keep reminding'));
    await tester.pumpAndSettle();
    expect(note, findsOneWidget);
  });

  testWidgets('detail_shows_and_turns_off_keep_reminding', (tester) async {
    final engine = _setup(
      extra: [
        // Set with the CLI: not one of the app's four.
        item(
          'Pills',
          id: 'n',
          when: const WhenDto.allDay('2026-12-05'),
          nag: 20,
        ),
      ],
    );
    await pumpVelvet(tester, engine);
    expect(find.byIcon(Icons.notifications_outlined), findsOneWidget);
    await _openDetail(tester, 'Pills');
    expect(find.text('Every 20 min'), findsOneWidget);
    await tester.tap(find.byTooltip('Stop reminding'));
    await tester.pumpAndSettle();
    await _back(tester);
    final patch = (engine.commands.single as CommandDto_UpdateTask).patch;
    expect(patch.nag, const PatchNag.clear());
    expect(patch.when, const PatchWhen.keep());
  });

  testWidgets('date_dialog_blocks_repeat_for_a_parent_of_completed_subtasks', (
    tester,
  ) async {
    final mine = summary('My Tasks', open: 1);
    final trip = item('Plan trip', id: 'p');
    // Its only subtask is completed, in another list: the view shows none,
    // but the core still refuses a repeat.
    final engine = FakeEngineApi()
      ..listsResult = [mine]
      ..views[mine.key] = view(
        mine,
        open: [node(trip, const [], null, 0, true)],
      );
    engine.tasks['p'] = trip;
    await pumpVelvet(tester, engine);
    await _openDetail(tester, 'Plan trip');
    await tester.tap(find.text('Add date/time'));
    await tester.pumpAndSettle();
    final tile = find.widgetWithText(ListTile, 'Repeat');
    expect(tester.widget<ListTile>(tile).enabled, isFalse);
    expect(find.text('Tasks with subtasks can\'t repeat.'), findsOneWidget);
  });

  testWidgets('date_dialog_blocks_repeat_for_a_taskwarrior_repeat', (
    tester,
  ) async {
    final engine = _setup(
      extra: [item('Water plants', id: 'tw', repeatText: 'every monday')],
    );
    await pumpVelvet(tester, engine);
    await _openDetail(tester, 'Water plants');
    await tester.tap(find.text('Add date/time'));
    await tester.pumpAndSettle();
    final tile = find.widgetWithText(ListTile, 'Repeat');
    expect(tester.widget<ListTile>(tile).enabled, isFalse);
    expect(find.text('Repeats: every monday'), findsWidgets);
  });

  testWidgets('move_to_list_sends_move_task', (tester) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await _openDetail(tester, 'Call mum');
    await tester.tap(find.text('My Tasks'));
    await tester.pumpAndSettle();
    expect(find.text('Move task to'), findsOneWidget);
    // A leading check on the task's own list only.
    expect(find.byIcon(Icons.check), findsOneWidget);
    await tester.tap(
      find.descendant(
        of: find.byType(BottomSheet),
        matching: find.text('Errands'),
      ),
    );
    await tester.pumpAndSettle();
    final m = engine.commands.single as CommandDto_MoveTask;
    expect(m.id, 'b');
    expect(m.to.list, _errandsKey);
    expect(m.to.parent, isNull);
  });

  testWidgets('delete_with_undo', (tester) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await _openDetail(tester, 'Call mum');
    await tester.tap(find.byTooltip('More options'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Delete'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 500));
    expect(engine.commands.single, const CommandDto.deleteTask(id: 'b'));
    expect(find.text('Task deleted'), findsOneWidget);
    expect(find.byTooltip('Create new task'), findsOneWidget);
    await tester.pump(const Duration(milliseconds: 500));
    await tester.tap(find.text('Undo'));
    await tester.pump();
    expect(engine.commands.last, const CommandDto.undo());
    await tester.pumpAndSettle();
  });

  testWidgets('mark_completed_completes_and_leaves', (tester) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await _openDetail(tester, 'Call mum');
    await tester.enterText(find.widgetWithText(TextField, 'Add details'), 'x');
    await tester.tap(find.text('Mark completed'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 500));
    // One save, then the completion.
    expect(engine.commands[0], isA<CommandDto_UpdateTask>());
    expect(engine.commands[1], const CommandDto.complete(id: 'b'));
    expect(find.text('Task completed'), findsOneWidget);
    expect(find.byTooltip('Create new task'), findsOneWidget);
    await tester.pumpAndSettle(const Duration(seconds: 5));
  });

  testWidgets('deadline_field_editable', (tester) async {
    final t = item('Report', id: 'r', when: const WhenDto.allDay('2026-12-10'));
    final engine = _setup(extra: [t]);
    await pumpVelvet(tester, engine);
    await _openDetail(tester, 'Report');
    // The deadline row sits above the date/time row.
    expect(
      tester.getTopLeft(find.text('Add deadline')).dy,
      lessThan(tester.getTopLeft(find.text('Thursday')).dy),
    );
    await tester.tap(find.text('Add deadline'));
    await tester.pumpAndSettle();
    expect(find.text('Select deadline'), findsOneWidget);
    // Google's headline format, not "Fri, Dec 11".
    expect(find.text('Dec 11, 2026'), findsOneWidget);
    // Default: the day after the task's date.
    await tester.tap(find.text('OK'));
    await tester.pumpAndSettle();
    expect(find.text('Due Fri, Dec 11'), findsOneWidget);
    await _back(tester);
    final u = _updates(engine).single as CommandDto_UpdateTask;
    expect(u.patch.deadline, const PatchDate.set_('2026-12-11'));
  });

  testWidgets('a_passed_deadline_is_red_in_the_details', (tester) async {
    final engine = _setup(
      extra: [item('Filed', id: 'f', deadline: '2026-12-03')],
    );
    await pumpVelvet(tester, engine);
    await _openDetail(tester, 'Filed');
    final chip = tester.widget<OutlinedInputChip>(
      find.ancestor(
        of: find.text('Due yesterday'),
        matching: find.byType(OutlinedInputChip),
      ),
    );
    expect(chip.overdue, isTrue);
  });

  testWidgets('deadline_can_be_cleared', (tester) async {
    final d = item('Filed', id: 'f', deadline: '2026-12-20');
    final engine2 = _setup(extra: [d]);
    await pumpVelvet(tester, engine2);
    await _openDetail(tester, 'Filed');
    await tester.tap(find.byTooltip('Clear deadline'));
    await tester.pumpAndSettle();
    await _back(tester);
    final u2 = _updates(engine2).single as CommandDto_UpdateTask;
    expect(u2.patch.deadline, const PatchDate.clear());
  });

  testWidgets('deadline_defaults_to_tomorrow_without_a_date', (tester) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await _openDetail(tester, 'Call mum');
    await tester.tap(find.text('Add deadline'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('OK'));
    await tester.pumpAndSettle();
    await _back(tester);
    final u = _updates(engine).single as CommandDto_UpdateTask;
    expect(u.patch.deadline, const PatchDate.set_('2026-12-05'));
  });

  testWidgets('sync_runs_while_undo_snackbar_visible', (tester) async {
    final engine = _setup();
    const account = AccountRecord(
      email: 'me@example.com',
      clientId: 'fake-client',
      keyFormat: 2,
    );
    await pumpVelvet(
      tester,
      engine,
      account: account,
      lastClientId: account.clientId,
    );
    await tester.tap(find.byIcon(Icons.radio_button_unchecked).first);
    await tester.pump();
    await tester.pump();
    expect(find.text('2 tasks completed'), findsOneWidget);
    // Past the 2 s edit debounce, snackbar still up: the sync has run.
    await tester.pump(const Duration(seconds: 3));
    expect(find.text('2 tasks completed'), findsOneWidget);
    expect(engine.callsTo('syncSession'), hasLength(1));
    await tester.tap(find.text('Undo'));
    await tester.pump();
    expect(engine.commands.last, const CommandDto.undo());
    await tester.pumpAndSettle();
  });

  testWidgets('new_command_dismisses_undo_snackbar', (tester) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await tester.tap(find.byIcon(Icons.radio_button_unchecked).first);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 500));
    expect(find.text('Undo'), findsOneWidget);
    await tester.tap(find.byTooltip('Not starred').first);
    await tester.pumpAndSettle();
    expect(find.text('Undo'), findsNothing);
    expect(engine.commands, hasLength(2));
  });

  testWidgets('a_late_answer_does_not_leave_undo_for_the_next_command', (
    tester,
  ) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    // Both wait, as behind a sync; the engine answers them in order.
    final complete = engine.execGate = Completer<void>();
    await tester.tap(find.byIcon(Icons.radio_button_unchecked).first);
    await tester.pump();
    final star = engine.execGate = Completer<void>();
    await tester.tap(find.byTooltip('Not starred').last);
    await tester.pump();
    expect(engine.commands, [
      const CommandDto.complete(id: 'a'),
      isA<CommandDto_UpdateTask>(),
    ]);
    complete.complete();
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 500));
    expect(find.text('Undo'), findsOneWidget);
    star.complete();
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 500));
    expect(find.text('Undo'), findsNothing);
    await tester.pumpAndSettle();
  });

  testWidgets('undo_false_shows_couldnt_undo', (tester) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await tester.tap(find.byIcon(Icons.radio_button_unchecked).first);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 500));
    engine.execResult = const CommandOutputDto.undone(false);
    await tester.tap(find.text('Undo'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 500));
    expect(engine.commands.last, const CommandDto.undo());
    expect(find.text("Couldn't undo"), findsOneWidget);
    await tester.pumpAndSettle(const Duration(seconds: 5));
  });

  testWidgets('fixed_draft_after_failed_save_saves_on_back', (tester) async {
    final engine = _setup();
    await pumpVelvet(tester, engine);
    await _openDetail(tester, 'Call mum');
    await tester.enterText(find.widgetWithText(TextField, 'Add details'), 'x');
    engine.failNext = const VelvetException(
      'invalid_input',
      "a task with subtasks can't repeat",
    );
    await _back(tester);
    expect(
      find.text(
        "A task with subtasks can't repeat. Go back again to discard your changes.",
      ),
      findsOneWidget,
    );
    expect(find.byTooltip('Create new task'), findsNothing);
    await tester.enterText(find.widgetWithText(TextField, 'x'), 'xy');
    await _back(tester);
    final ups = _updates(engine);
    expect(ups, hasLength(2));
    expect((ups.last as CommandDto_UpdateTask).patch.details, 'xy');
    expect(find.byTooltip('Create new task'), findsOneWidget);
  });

  Future<void> setRepeat(WidgetTester tester) async {
    await tester.tap(find.text('Add date/time'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Repeat'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Done'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Done'));
    await tester.pumpAndSettle();
  }

  testWidgets('second_back_saves_without_the_repeat', (tester) async {
    final engine = _setup()
      ..refuseCommand = (c) =>
          c is CommandDto_UpdateTask && c.patch.repeat is! PatchRepeat_Keep
          ? const VelvetException(
              'invalid_input',
              "a task with subtasks can't repeat",
            )
          : null;
    await pumpVelvet(tester, engine);
    await _openDetail(tester, 'Call mum');
    await tester.enterText(find.widgetWithText(TextField, 'Call mum'), 'Ring');
    await setRepeat(tester);
    await _back(tester);
    expect(
      find.text(
        "A task with subtasks can't repeat. Go back again to save your other changes.",
      ),
      findsOneWidget,
    );
    expect(find.byTooltip('Create new task'), findsNothing);
    await _back(tester);
    final ups = _updates(engine);
    expect(ups, hasLength(2));
    final last = (ups.last as CommandDto_UpdateTask).patch;
    expect(last.title, 'Ring');
    expect(last.repeat, isA<PatchRepeat_Keep>());
    expect(
      find.text(
        "Saved your other changes. The repeat wasn't saved: a task with subtasks can't repeat",
      ),
      findsOneWidget,
    );
    expect(find.byTooltip('Create new task'), findsOneWidget);
  });

  group('a save on leaving the app whose repeat is refused', () {
    VelvetException? refuse(CommandDto c) =>
        c is CommandDto_UpdateTask && c.patch.repeat is! PatchRepeat_Keep
        ? const VelvetException(
            'invalid_input',
            "a task with subtasks can't repeat",
          )
        : null;

    /// "Call mum" open, renamed and made to repeat.
    Future<FakeEngineApi> edited(WidgetTester tester) async {
      final engine = _setup()..refuseCommand = refuse;
      await pumpVelvet(tester, engine);
      await _openDetail(tester, 'Call mum');
      await tester.enterText(
        find.widgetWithText(TextField, 'Call mum'),
        'Ring',
      );
      await setRepeat(tester);
      return engine;
    }

    List<TaskPatchDto> patches(FakeEngineApi e) => [
      for (final c in _updates(e)) (c as CommandDto_UpdateTask).patch,
    ];

    testWidgets('after_back_was_refused', (tester) async {
      final engine = await edited(tester);
      await _back(tester);
      expect(find.textContaining('Go back again to save'), findsOneWidget);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.hidden);
      tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.paused);
      await tester.pump();
      expect(patches(engine), hasLength(2));
      expect(patches(engine).last.title, 'Ring');
      expect(patches(engine).last.repeat, isA<PatchRepeat_Keep>());
    });

    /// The app is left and opened again, before the save is answered.
    void leaveAndReturn(WidgetTester tester) {
      for (final s in const [
        AppLifecycleState.inactive,
        AppLifecycleState.hidden,
        AppLifecycleState.paused,
        AppLifecycleState.hidden,
        AppLifecycleState.inactive,
        AppLifecycleState.resumed,
      ]) {
        tester.binding.handleAppLifecycleStateChanged(s);
      }
    }

    testWidgets('saves the other edits', (tester) async {
      final engine = await edited(tester);
      leaveAndReturn(tester);
      await tester.pumpAndSettle();
      final sent = patches(engine);
      expect(sent, hasLength(2));
      expect(sent.last.title, 'Ring');
      expect(sent.last.when, isA<PatchWhen_Set>());
      expect(sent.last.repeat, isA<PatchRepeat_Keep>());

      // The page still has the repeat: going back says why it isn't saved.
      await _back(tester);
      expect(patches(engine), hasLength(3));
      expect(patches(engine).last.title, isNull);
      expect(patches(engine).last.repeat, isA<PatchRepeat_Set>());
      expect(
        find.textContaining("A task with subtasks can't repeat."),
        findsOneWidget,
      );
    });

    testWidgets('saves them when another task opens', (tester) async {
      final engine = await edited(tester);
      final router = GoRouter.of(tester.element(find.byType(TaskDetailScreen)));
      router.go('/');
      router.push('/task/a');
      await tester.pumpAndSettle();
      final sent = patches(engine);
      expect(sent, hasLength(2));
      expect(sent.last.title, 'Ring');
      expect(sent.last.repeat, isA<PatchRepeat_Keep>());
    });

    testWidgets('an edit made meanwhile survives', (tester) async {
      final engine = await edited(tester);
      final gate = engine.execGate = Completer<void>();
      leaveAndReturn(tester);
      await tester.pump();
      await tester.enterText(find.widgetWithText(TextField, 'Ring'), 'Ring 2');
      engine.execGate = null;
      gate.complete();
      await tester.pumpAndSettle();
      expect(patches(engine).last.title, 'Ring 2');
      expect(find.text('Ring 2'), findsOneWidget);
    });

    testWidgets('an edit saved meanwhile is not undone', (tester) async {
      final engine = await edited(tester);
      final gate = engine.execGate = Completer<void>();
      leaveAndReturn(tester);
      await tester.pump();
      await tester.enterText(find.widgetWithText(TextField, 'Ring'), 'Ring 2');
      engine.execGate = null;
      await _back(tester);
      expect(find.byType(TaskDetailScreen), findsNothing);
      expect(patches(engine).last.title, 'Ring 2');
      gate.complete();
      await tester.pumpAndSettle();
      expect(patches(engine), hasLength(3));
      expect(patches(engine).last.title, 'Ring 2');
      expect(patches(engine).last.when, isA<PatchWhen_Set>());
    });

    testWidgets('another failure keeps the repeat for the next save', (
      tester,
    ) async {
      final engine = await edited(tester);
      engine.refuseCommand = (_) => const VelvetException('storage', 'no');
      leaveAndReturn(tester);
      await tester.pumpAndSettle();
      expect(patches(engine), hasLength(1));
      engine.refuseCommand = null;
      await _back(tester);
      expect(patches(engine).last.title, 'Ring');
      expect(patches(engine).last.repeat, isA<PatchRepeat_Set>());
    });
  });

  testWidgets('second_back_discards_when_nothing_else_saves', (tester) async {
    final engine = _setup()
      ..refuseCommand = (c) => c is CommandDto_UpdateTask
          ? const VelvetException(
              'invalid_input',
              "a task with subtasks can't repeat",
            )
          : null;
    await pumpVelvet(tester, engine);
    await _openDetail(tester, 'Call mum');
    await tester.enterText(find.widgetWithText(TextField, 'Call mum'), 'Ring');
    await setRepeat(tester);
    await _back(tester);
    expect(find.byTooltip('Create new task'), findsNothing);
    await _back(tester);
    expect(_updates(engine), hasLength(2));
    expect(find.text("Your changes weren't saved."), findsOneWidget);
    expect(find.byTooltip('Create new task'), findsOneWidget);
  });

  testWidgets('add_sheet_shows_core_message_for_invalid_input', (tester) async {
    final engine = _setup()
      ..failNext = const VelvetException('invalid_input', 'nope, not valid');
    await pumpVelvet(tester, engine);
    await tester.tap(find.byTooltip('Create new task'));
    await tester.pumpAndSettle();
    await tester.enterText(find.widgetWithText(TextField, 'New task'), 'T');
    await tester.pump();
    await tester.tap(find.widgetWithText(TextButton, 'Save'));
    await tester.pumpAndSettle();
    expect(find.text('Nope, not valid.'), findsOneWidget);
  });

  test('next_whole_hour_clamps_at_23', () {
    expect(nextWholeHour(DateTime(2026, 12, 4, 14, 10)).hour, 15);
    final late = nextWholeHour(DateTime(2026, 12, 4, 23, 30));
    expect((late.hour, late.minute), (23, 59));
  });
}
