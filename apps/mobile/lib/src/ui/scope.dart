import 'dart:async';

import 'package:flutter/material.dart';
import 'package:go_router/go_router.dart';
import 'package:timezone/timezone.dart' as tz;

import '../account/account_service.dart';
import '../account/signin.dart';
import '../core/engine.dart';
import '../rust/api/types.dart';
import '../widgets/widget_open.dart';
import '../platform/platform_info.dart';
import '../push/push_service.dart';
import '../reminders/permissions.dart';
import '../state/clock.dart';
import '../state/secret_store.dart';
import '../state/settings.dart';
import '../state/sync_controller.dart';
import '../state/tab_id.dart';
import '../state/views.dart';
import '../util/date_labels.dart';
import 'common/run_command.dart';
import 'common/undo_snackbar.dart';
import 'device_io.dart';
import 'home/held.dart';
import 'lists/list_menu_sheet.dart';
import 'lists/sort_sheet.dart';
import 'motion.dart';
import 'task/add_task_sheet.dart';

/// What the rows, the FAB and the sheets do when touched. The defaults are the
/// real behaviour; tests subclass it to record or replace calls.
class TaskActions {
  const TaskActions();

  /// Complete, then "Task completed" with Undo ("3 tasks completed" for a
  /// parent with two open subtasks, "Task completed. Next: Tomorrow" for a
  /// repeat). With [hold] (the row's circle) the row stays a moment first
  /// (see [HeldController]); not with reduced motion.
  /// [openSubtasks] is what completing the task completes besides it, when
  /// the caller knows (search, the agenda); else it is read from the list.
  Future<void> complete(
    BuildContext context,
    TaskItemDto task, {
    bool hold = false,
    int? openSubtasks,
  }) async {
    final scope = VelvetScope.of(context);
    final messenger = ScaffoldMessenger.of(context);
    final held = hold && !reduceMotion(context) ? scope.held : null;
    held?.hold(task, null);
    // Read before the views refresh without it.
    final subtasks = openSubtasks ?? _openSubtasks(scope, task);
    final out = await runCommand(
      scope,
      CommandDto.complete(id: task.id),
      failed: (_) => showNote(messenger, 'Couldn\'t complete the task'),
    );
    if (out == null) {
      held?.release(task.id);
      return;
    }
    // A repeating task's next occurrence waits for the row to go.
    var next = '';
    if (out case CommandOutputDto_Successor(:final field0?)) {
      held?.hold(task, field0);
      // Only for the message: without it, the task is completed all the same.
      try {
        final when = scope.engine.task(field0)?.when;
        if (when != null) next = nextLabel(when, scope.clock.now(), tz.local);
      } on VelvetException {
        // "Task completed" then.
      }
    }
    showUndoSnackbar(
      messenger,
      next.isNotEmpty
          ? 'Task completed. $next'
          : subtasks > 0
          ? '${1 + subtasks} tasks completed'
          : 'Task completed',
      () => undo(scope, messenger),
    );
  }

  /// [task]'s open subtasks, as its list's view counts them: waiting ones and
  /// ones in other lists too (0 for a subtask, or when the list can't be
  /// read).
  static int _openSubtasks(VelvetScope scope, TaskItemDto task) {
    try {
      for (final n in scope.views.viewOf(task.list).open) {
        if (n.task.id == task.id) return n.openSubtasks;
      }
    } on VelvetException {
      // The list is gone: the message just says "Task completed".
    }
    return 0;
  }

  /// A completed task's filled tick.
  Future<void> uncomplete(BuildContext context, TaskItemDto task) async {
    final scope = VelvetScope.of(context);
    final messenger = ScaffoldMessenger.of(context);
    await runCommand(
      scope,
      CommandDto.uncomplete(id: task.id),
      failed: (_) => showNote(messenger, 'Couldn\'t update the task'),
    );
  }

  Future<void> toggleStar(BuildContext context, TaskItemDto task) async {
    final scope = VelvetScope.of(context);
    final messenger = ScaffoldMessenger.of(context);
    await runCommand(
      scope,
      CommandDto.updateTask(
        id: task.id,
        patch: TaskPatchDto(
          when: const PatchWhen.keep(),
          deadline: const PatchDate.keep(),
          repeat: const PatchRepeat.keep(),
          nag: const PatchNag.keep(),
          priority: const PatchPriority.keep(),
          addTags: const [],
          removeTags: const [],
          starred: !task.starred,
        ),
      ),
      failed: (_) => showNote(messenger, 'Couldn\'t update the task'),
    );
  }

  /// Sends `Undo` for the last command.
  Future<void> undo(VelvetScope scope, ScaffoldMessengerState messenger) =>
      undoLast(scope, messenger);

  /// The FAB. [list] is null on the Starred tab: the task is starred, and the
  /// sheet offers the lists, starting at the default one.
  Future<void> newTask(BuildContext context, ListKeyDto? list) =>
      showAddTaskSheet(
        context,
        list ?? const ListKeyDto.myTasks(),
        starred: list == null,
        pickList: list == null,
      );

  /// A tap on a home screen widget: a task, or a "+". A sheet that is already
  /// open stays, with what was typed in it.
  Future<void> openFromWidget(BuildContext context, WidgetOpen open) async {
    final router = GoRouter.of(context)..go('/');
    if (open is OpenTask) unawaited(router.push('/task/${open.id}'));
    if (open is! OpenAdd) return;
    // The pages `go` closes take a sheet shown over them along, so they have to
    // be gone first.
    await WidgetsBinding.instance.endOfFrame;
    if (addTaskSheetOpen || !context.mounted) return;
    // Under the sheet, the list it adds to.
    if (!open.pickList) askedTab.value = tabIdOf(open.list);
    await showAddTaskSheet(
      context,
      open.list ?? const ListKeyDto.myTasks(),
      starred: open.list == null,
      pickList: open.pickList || open.list == null,
      when: open.day == null ? null : WhenDto.allDay(open.day!),
    );
  }

  /// The "Change sort order" button.
  Future<void> sortOrder(BuildContext context, ListKeyDto list) =>
      showSortSheet(context, list);

  /// Starred's "Change sort order" button.
  Future<void> starredSortOrder(BuildContext context) =>
      showStarredSortSheet(context);

  /// The "More options" button. Returns the list's key afterwards.
  Future<ListKeyDto?> listMenu(BuildContext context, ListKeyDto list) =>
      showListMenu(context, list);
}

/// The app's long-lived objects, for any widget below the router.
class VelvetScope extends InheritedWidget {
  const VelvetScope({
    super.key,
    required this.engine,
    required this.settings,
    required this.views,
    required this.sync,
    required this.clock,
    required this.secrets,
    required this.accounts,
    required this.signIn,
    required this.held,
    this.io = const PlatformIo(),
    this.platform = const PlatformInfo(),
    this.hooks = const AppHooks(),
    this.actions = const TaskActions(),
    this.permissions,
    this.push,
    required super.child,
  });

  final EngineApi engine;
  final AppSettings settings;
  final ViewsController views;
  final SyncController sync;
  final Clock clock;

  /// The device's secrets (session, keys), in secure storage.
  final SecretStore secrets;

  /// The account operations (sign out, devices, key, ...).
  final AccountService accounts;

  /// The app's one sign-in; run its steps through
  /// [AccountService.signInOp].
  final SignIn signIn;

  /// Rows completed here that stay on screen a moment.
  final HeldController held;

  /// Camera, file picker and share sheet; tests replace it.
  final DeviceIo io;

  /// The app's version and other installed apps' labels; tests replace it.
  final PlatformInfo platform;

  /// Places later tasks plug into (see [AppHooks]).
  final AppHooks hooks;
  final TaskActions actions;

  /// Notification, exact-alarm and battery permissions; null in tests that
  /// do not need them.
  final Permissions? permissions;

  /// Instant sync; null in tests that do not need it (no row).
  final PushService? push;

  static VelvetScope of(BuildContext context) {
    final s = context.dependOnInheritedWidgetOfExactType<VelvetScope>();
    assert(s != null, 'No VelvetScope above this context');
    return s!;
  }

  @override
  bool updateShouldNotify(VelvetScope old) =>
      engine != old.engine ||
      settings != old.settings ||
      views != old.views ||
      sync != old.sync ||
      clock != old.clock ||
      secrets != old.secrets ||
      accounts != old.accounts ||
      signIn != old.signIn ||
      held != old.held ||
      io != old.io ||
      platform != old.platform ||
      hooks != old.hooks ||
      actions != old.actions ||
      permissions != old.permissions ||
      push != old.push;
}
