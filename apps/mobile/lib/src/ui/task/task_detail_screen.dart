import 'dart:async';

import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter/material.dart';
import 'package:go_router/go_router.dart';
import 'package:timezone/timezone.dart' as tz;

import '../../core/engine.dart';
import '../../rust/api/types.dart';
import '../../util/date_labels.dart';
import '../../util/nag_label.dart';
import '../../util/priorities.dart';
import '../../state/views.dart';
import '../../util/repeat_presets.dart';
import '../../util/tags.dart';
import '../../util/when_parts.dart';
import '../common/link_text_controller.dart';
import '../common/run_command.dart';
import '../common/undo_snackbar.dart';
import '../error_text.dart';
import '../home/chips.dart' show deadlineIcon, nagIcon;
import '../home/task_row.dart';
import '../scope.dart';
import '../tags/tag_picker.dart';
import 'add_task_sheet.dart';
import 'date_fields.dart';
import 'date_time_picker.dart';
import 'move_to_list_sheet.dart';
import 'repeat_blocked.dart';
import '../theme.dart';

/// One task, edited as a draft: title, details, deadline, date/time, repeat,
/// priority, tags, star. Leaving (back button, gesture, app bar) saves one `UpdateTask` with
/// only what changed; a cleared title is not sent, so the old one stays.
class TaskDetailScreen extends StatefulWidget {
  const TaskDetailScreen(this.id, {super.key});

  final String id;

  @override
  State<TaskDetailScreen> createState() => _TaskDetailScreenState();
}

class _TaskDetailScreenState extends State<TaskDetailScreen>
    with WidgetsBindingObserver {
  TaskItemDto? _task;
  final _titleFocus = FocusNode();
  final _detailsFocus = FocusNode();
  late final LinkTextController _title;
  late final LinkTextController _details;
  WhenDto? _when;
  String? _deadline;
  RepeatRuleDto? _repeat;
  int? _nag;
  String? _priority;

  /// The priority as the engine has it. The page follows it (another device's
  /// change) unless the draft has another.
  String? _savedPriority;

  /// The task's tags as the engine has them, and what the draft adds and
  /// removes: a tag renamed or deleted while the page is open, or changed on
  /// another device, is then neither shown nor written back.
  List<String> _savedTags = const [];
  Set<String> _addTags = {};
  Set<String> _removeTags = {};

  /// Tells the open picker that the tags above changed.
  final _tagsChanged = ValueNotifier(0);

  /// Saves that run while the page stays open.
  int _sending = 0;
  StreamSubscription<TagChange>? _tagSub;

  bool _starred = false;
  bool _init = false;
  bool _leaving = false;

  /// The draft as it was when a save failed; the next leave discards it only
  /// if it is still exactly that (an edit since means try saving again).
  int? _failedDraft;

  /// The core's message when that failure was a refusal and the draft had a
  /// repeat change: the next leave then saves the other edits without it.
  String? _refusedRepeat;

  /// The values the screen opened with, to send only what the user changed.
  TaskItemDto? _base;

  /// Kept for the saves that run when there is no context (dispose).
  VelvetScope? _scope;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_init) return;
    _init = true;
    _scope = VelvetScope.of(context);
    WidgetsBinding.instance.addObserver(this);
    final t = VelvetScope.of(context).engine.task(widget.id);
    _task = _base = t;
    _title = LinkTextController(
      text: t?.title ?? '',
      focus: _titleFocus,
      onOpen: _openLink,
    );
    _details = LinkTextController(
      text: t?.details ?? '',
      focus: _detailsFocus,
      onOpen: _openLink,
    );
    _when = t?.when;
    _deadline = t?.deadline;
    _repeat = t?.repeat;
    _nag = t?.nag;
    _priority = _savedPriority = t?.priority;
    _starred = t?.starred ?? false;
    _savedTags = t?.tags ?? const [];
    final views = _scope!.views..addListener(_readSaved);
    _tagSub = views.tagChanges.listen(_tagChanged);
  }

  /// The draft's tags.
  List<String> get _tags =>
      sortTags({..._savedTags, ..._addTags}.difference(_removeTags));

  void _setTag(String tag, bool on) => _setTags(() {
    if (on) {
      _removeTags.remove(tag);
      if (!_savedTags.contains(tag)) _addTags.add(tag);
    } else {
      _addTags.remove(tag);
      if (_savedTags.contains(tag)) _removeTags.add(tag);
    }
  });

  void _setTags(VoidCallback change) {
    setState(change);
    _tagsChanged.value++;
  }

  /// The engine changed. While a save is under way it may not have it yet.
  void _readSaved() {
    if (!mounted || _sending > 0) return;
    final TaskItemDto? saved;
    try {
      saved = _scope!.engine.task(widget.id);
    } on VelvetException {
      return;
    }
    if (saved == null) return;
    final TaskItemDto(:priority, :tags) = saved;
    if (priority != _savedPriority) {
      setState(() {
        if (_priority == _savedPriority) _priority = priority;
        _savedPriority = priority;
      });
    }
    if (!listEquals(tags, _savedTags)) _setTags(() => _savedTags = tags);
  }

  void _tagChanged(TagChange change) {
    if (!mounted) return;
    Set<String> follow(Set<String> tags) => {
      for (final t in tags) ?change.follow(t),
    };
    _setTags(() {
      _addTags = follow(_addTags);
      // Merged, only the tag taken off goes: the task keeps the other. It
      // stays here for an Undo, and is sent only if the task has it.
      if (!change.merged) _removeTags = follow(_removeTags);
    });
  }

  Future<void> _openLink(Uri url) async {
    final scope = VelvetScope.of(context);
    final messenger = ScaffoldMessenger.of(context);
    try {
      await scope.io.openUrl(url);
    } on Object {
      showNote(messenger, "Couldn't open the link");
    }
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    // The process may be killed while the app is in the background, so the
    // draft is saved as soon as the app is left.
    if (state == AppLifecycleState.paused ||
        state == AppLifecycleState.inactive) {
      _saveInBackground();
      _tagsChanged.value++;
    }
  }

  /// Saves the draft without waiting and without any context: for the app
  /// being left and for the screen being torn down by something other than
  /// back (a notification opening another task). Not while a leave, complete
  /// or delete is under way (they own the draft). A draft that just failed to
  /// save isn't sent again (the person was told), unless only its repeat was
  /// refused: then the rest is.
  void _saveInBackground() {
    final scope = _scope;
    if (scope == null || _leaving) return;
    final failed = _draftUnchangedSinceFailure;
    if (failed && _refusedRepeat == null) return;
    _sendDraft(scope, withRepeat: !failed);
  }

  /// Sends what the draft changed, without its repeat if not [withRepeat].
  void _sendDraft(VelvetScope scope, {bool withRepeat = true}) {
    final patch = _patch(withRepeat: withRepeat);
    if (patch == null) return;
    // What is sent becomes the base now, so a leave right after sends only
    // newer edits (and editing back to the old value still counts as a
    // change). A failure puts the old base back.
    final before = _base!;
    final (tags, added, removed) = (_savedTags, _addTags, _removeTags);
    final priority = _savedPriority;
    _savedPriority = _priority;
    _base = _asSaved(before, patch);
    _savedTags = _tags;
    _addTags = {};
    _removeTags = {};
    _sending++;
    var refused = false;
    unawaited(
      runCommand(
        scope,
        CommandDto.updateTask(id: widget.id, patch: patch),
        failed: (f) => refused = f.kind == 'invalid_input',
      ).then((out) {
        _sending--;
        if (out == null) {
          _base = before;
          _savedTags = tags;
          _savedPriority = priority;
          // What was changed since goes over what was sent.
          final since = _addTags;
          _addTags = {...added.difference(_removeTags), ...since};
          _removeTags = {...removed.difference(since), ..._removeTags};
          if (mounted) _tagsChanged.value++;
          // Maybe only the repeat was refused. The draft is read again: an
          // edit made since must not be undone by what was sent before it.
          if (refused && patch.repeat is! PatchRepeat_Keep) {
            _sendDraft(scope, withRepeat: false);
          }
        } else {
          _forgetFailure();
        }
        _readSaved();
      }),
    );
  }

  /// [b] with [patch] applied, as the draft now stands.
  TaskItemDto _asSaved(TaskItemDto b, TaskPatchDto patch) => TaskItemDto(
    id: b.id,
    title: patch.title ?? b.title,
    details: patch.details ?? b.details,
    list: b.list,
    parent: b.parent,
    when: _when,
    overdue: b.overdue && _when == b.when,
    deadline: _deadline,
    starred: _starred,
    completed: b.completed,
    completedAt: b.completedAt,
    repeat: patch.repeat is PatchRepeat_Keep ? b.repeat : _repeat,
    next: b.next,
    nag: _nag,
    priority: b.priority,
    tags: b.tags,
    created: b.created,
  );

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _scope?.views.removeListener(_readSaved);
    _tagSub?.cancel();
    _saveInBackground();
    _tagsChanged.dispose();
    _title.dispose();
    _details.dispose();
    _titleFocus.dispose();
    _detailsFocus.dispose();
    super.dispose();
  }

  bool get _isSubtask => _task?.parent != null;

  /// Whether the task has any subtask that isn't deleted, completed ones too:
  /// that is what the core refuses a repeat for.
  bool _hasSubtasks(VelvetScope scope) {
    final task = _task;
    if (task == null) return false;
    try {
      return taskHasSubtasks(scope.views.viewOf(task.list), task.id);
    } on VelvetException {
      return false; // The list is gone.
    }
  }

  TaskPatchDto? _patch({bool withRepeat = true}) {
    final b = _base;
    if (b == null) return null;
    final title = _title.text.trim();
    final details = _details.text;
    final patch = TaskPatchDto(
      title: title.isNotEmpty && title != b.title ? title : null,
      details: details != b.details ? details : null,
      when: _when == b.when
          ? const PatchWhen.keep()
          : _when == null
          ? const PatchWhen.clear()
          : PatchWhen.set_(_when!),
      deadline: _deadline == b.deadline
          ? const PatchDate.keep()
          : _deadline == null
          ? const PatchDate.clear()
          : PatchDate.set_(_deadline!),
      starred: _starred != b.starred ? _starred : null,
      repeat: !withRepeat || ruleEquals(_repeat, b.repeat)
          ? const PatchRepeat.keep()
          : _repeat == null
          ? const PatchRepeat.clear()
          : PatchRepeat.set_(_repeat!),
      nag: patchNag(b.nag, _nag),
      priority: _priority == _savedPriority
          ? const PatchPriority.keep()
          : _priority == null
          ? const PatchPriority.clear()
          : PatchPriority.set_(_priority!),
      addTags: [
        for (final t in _addTags)
          if (!_savedTags.contains(t)) t,
      ],
      removeTags: [
        for (final t in _removeTags)
          if (_savedTags.contains(t)) t,
      ],
    );
    final unchanged =
        patch.title == null &&
        patch.details == null &&
        patch.starred == null &&
        patch.when is PatchWhen_Keep &&
        patch.deadline is PatchDate_Keep &&
        patch.repeat is PatchRepeat_Keep &&
        patch.nag is PatchNag_Keep &&
        patch.priority is PatchPriority_Keep &&
        patch.addTags.isEmpty &&
        patch.removeTags.isEmpty;
    return unchanged ? null : patch;
  }

  int _draftHash() => Object.hash(
    _title.text,
    _details.text,
    _when,
    _deadline,
    _repeat == null ? null : repeatSummary(_repeat!),
    _nag,
    _priority,
    Object.hashAll(_tags),
    _starred,
  );

  bool get _draftUnchangedSinceFailure =>
      _failedDraft != null && _failedDraft == _draftHash();

  void _forgetFailure() => _failedDraft = _refusedRepeat = null;

  /// Saves the draft. True when there was nothing to save or it was saved.
  Future<bool> _save() async {
    final patch = _patch();
    if (patch == null) return true;
    final scope = VelvetScope.of(context);
    final messenger = ScaffoldMessenger.of(context);
    final out = await runCommand(
      scope,
      CommandDto.updateTask(id: widget.id, patch: patch),
      failed: (f) {
        _failedDraft = _draftHash();
        final refused = f.kind == 'invalid_input';
        final withRepeat = patch.repeat is! PatchRepeat_Keep;
        _refusedRepeat = refused && withRepeat ? f.message : null;
        showNote(
          messenger,
          refused
              ? '${failureSentence(f)} Go back again to ${withRepeat ? 'save your other changes' : 'discard your changes'}.'
              : "Couldn't save changes. Go back again to discard your changes.",
        );
      },
    );
    if (out != null) _forgetFailure();
    return out != null;
  }

  /// The second leave after a refused save: sends the draft again without its
  /// repeat. Every way out of here leaves the screen, and says what happened.
  Future<void> _saveWithoutRepeat(String refusal) async {
    final scope = VelvetScope.of(context);
    final messenger = ScaffoldMessenger.of(context);
    final patch = _patch();
    var saved = false;
    if (patch != null) {
      final rest = TaskPatchDto(
        title: patch.title,
        details: patch.details,
        when: patch.when,
        deadline: patch.deadline,
        starred: patch.starred,
        repeat: const PatchRepeat.keep(),
        nag: patch.nag,
        priority: patch.priority,
        addTags: patch.addTags,
        removeTags: patch.removeTags,
      );
      final others =
          rest.title != null ||
          rest.details != null ||
          rest.starred != null ||
          rest.when is! PatchWhen_Keep ||
          rest.nag is! PatchNag_Keep ||
          rest.priority is! PatchPriority_Keep ||
          rest.addTags.isNotEmpty ||
          rest.removeTags.isNotEmpty ||
          rest.deadline is! PatchDate_Keep;
      if (others) {
        saved =
            await runCommand(
              scope,
              CommandDto.updateTask(id: widget.id, patch: rest),
              failed: (_) {},
            ) !=
            null;
      }
    }
    showNote(
      messenger,
      saved
          ? "Saved your other changes. The repeat wasn't saved: $refusal"
          : "Your changes weren't saved.",
    );
  }

  /// Saves and closes the page; with [tag], search takes its place, filtered
  /// by it. That way out only opens once the draft is saved.
  Future<void> _leave({String? tag}) async {
    if (_leaving) return;
    _leaving = true;
    // After a failed save the next leave gives up on what failed (saving the
    // rest if only the repeat was refused), so the screen can never trap the
    // user.
    final failedBefore = tag == null && _draftUnchangedSinceFailure;
    final refusal = _refusedRepeat;
    if (failedBefore) {
      if (refusal != null) {
        await _saveWithoutRepeat(refusal);
      } else {
        showNote(ScaffoldMessenger.of(context), "Your changes weren't saved.");
      }
      if (!mounted) return;
      Navigator.of(context).pop();
      return;
    }
    final ok = await _save();
    if (!mounted) return;
    if (!ok) {
      _leaving = false;
      return;
    }
    if (tag != null) {
      context.pushReplacement('/search', extra: tag);
    } else {
      Navigator.of(context).pop();
    }
  }

  Future<void> _pickTags() async {
    final edit = await showTagPicker(
      context,
      ticked: () => _tags,
      own: () => {..._savedTags, ..._tags},
      changed: _tagsChanged,
      onChanged: _setTag,
    );
    if (!edit || !mounted || _leaving) return;
    // Saved first, as in leaving: a tag just made is there to edit, and a
    // rename or delete (and its Undo) is of what the task has.
    final patch = _patch();
    if (patch != null) {
      _leaving = true;
      final saved = _asSaved(_base!, patch);
      final ok = await _save();
      _leaving = false;
      if (!ok || !mounted) return;
      _base = saved;
      _addTags.removeAll(patch.addTags);
      _removeTags.removeAll(patch.removeTags);
      _readSaved();
    }
    await context.push('/tags');
  }

  Future<void> _complete() async {
    if (_leaving) return;
    _leaving = true;
    final task = _task!;
    final scope = VelvetScope.of(context);
    final navigator = Navigator.of(context);
    if (!_draftUnchangedSinceFailure && !await _save()) {
      _leaving = false;
      return;
    }
    if (!mounted) return;
    if (task.completed) {
      await scope.actions.uncomplete(context, task);
    } else {
      await scope.actions.complete(context, task);
    }
    if (mounted) navigator.pop();
  }

  Future<void> _delete() async {
    if (_leaving) return;
    _leaving = true;
    final scope = VelvetScope.of(context);
    final messenger = ScaffoldMessenger.of(context);
    final navigator = Navigator.of(context);
    final out = await runCommand(
      scope,
      CommandDto.deleteTask(id: widget.id),
      failed: (_) => showNote(messenger, 'Couldn\'t delete the task'),
    );
    if (out == null) {
      _leaving = false;
      return;
    }
    if (mounted) navigator.pop();
    showUndoSnackbar(
      messenger,
      'Task deleted',
      () => scope.actions.undo(scope, messenger),
    );
  }

  Future<void> _move() async {
    final task = _task!;
    final scope = VelvetScope.of(context);
    final messenger = ScaffoldMessenger.of(context);
    final to = await showMoveToListSheet(context, task.list);
    if (to == null) return;
    final out = await runCommand(
      scope,
      CommandDto.moveTask(
        id: widget.id,
        to: MoveToDto(list: to),
      ),
      failed: (_) => showNote(messenger, 'Couldn\'t move the task'),
    );
    if (out != null && mounted) {
      setState(() => _task = scope.engine.task(widget.id) ?? task);
    }
  }

  Future<void> _pickDate() async {
    final pick = await showDateTimePicker(
      context,
      when: _when,
      repeat: _repeat,
      nag: _nag,
      // A repeat Velvet can't edit (Taskwarrior's `every monday`) stays as it is.
      repeatBlocked: _task?.repeatText != null
          ? 'Repeats: ${_task!.repeatText}'
          : repeatBlocked(
              isSubtask: _isSubtask,
              hasSubtasks: _hasSubtasks(VelvetScope.of(context)),
              deadline: _deadline,
              // The repeat as saved, not the draft: adding one here doesn't block it.
              repeating: _task?.repeat != null,
            ),
      deadline: _deadline,
    );
    if (pick == null || !mounted) return;
    setState(() {
      _when = pick.when;
      _repeat = pick.repeat;
      _nag = pick.nag;
    });
  }

  Future<void> _pickDeadline() async {
    final scope = VelvetScope.of(context);
    final today = todayYmd(scope.clock.now(), tz.local);
    final String initial;
    if (_deadline != null) {
      initial = _deadline!;
    } else if (_when != null) {
      initial = addDays(whenToParts(_when, scope.clock.now(), tz.local).ymd, 1);
    } else {
      initial = addDays(today, 1);
    }
    final picked = await showDeadlinePicker(
      context,
      helpText: 'Select deadline',
      initialDate: clampPickable(parseYmd(initial)),
      currentDate: parseYmd(today),
    );
    if (picked == null || !mounted) return;
    setState(() => _deadline = formatYmd(picked));
  }

  @override
  Widget build(BuildContext context) {
    final scope = VelvetScope.of(context);
    final task = _task;
    if (task == null) {
      return Scaffold(
        appBar: AppBar(),
        body: const Center(child: Text('Task not found')),
      );
    }
    final s = Theme.of(context).colorScheme;
    final now = scope.clock.now();
    final today = scope.views.today;
    final listName = scope.views.lists
        .where((l) => l.key == task.list)
        .map((l) => l.name)
        .firstOrNull;

    return PopScope(
      canPop: false,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop) _leave();
      },
      // Google draws the page on a rounded-top `surface` sheet that ends above
      // "Mark completed", with the home-style background behind the button.
      child: Scaffold(
        body: SafeArea(
          bottom: false,
          child: Padding(
            padding: const EdgeInsets.only(bottom: 16),
            child: Material(
              color: cardColor(s),
              clipBehavior: Clip.antiAlias,
              shape: const RoundedRectangleBorder(
                borderRadius: BorderRadius.vertical(top: Radius.circular(28)),
              ),
              child: Scaffold(
                backgroundColor: Colors.transparent,
                appBar: AppBar(
                  backgroundColor: Colors.transparent,
                  leading: BackButton(onPressed: _leave),
                  actions: [
                    IconButton(
                      tooltip: _starred ? 'Starred' : 'Not starred',
                      onPressed: () => setState(() => _starred = !_starred),
                      icon: Icon(
                        _starred ? Icons.star : Icons.star_border,
                        color: _starred ? s.primary : null,
                      ),
                    ),
                    PopupMenuButton<String>(
                      tooltip: 'More options',
                      onSelected: (v) {
                        if (v == 'delete') _delete();
                      },
                      itemBuilder: (_) => const [
                        PopupMenuItem(value: 'delete', child: Text('Delete')),
                      ],
                    ),
                  ],
                ),
                body: _content(scope, task, s, now, today, listName),
              ),
            ),
          ),
        ),
        bottomNavigationBar: SafeArea(
          child: Padding(
            padding: const EdgeInsets.fromLTRB(16, 0, 16, 12),
            child: Align(
              alignment: Alignment.centerRight,
              heightFactor: 1,
              child: FilledButton(
                onPressed: _complete,
                child: Text(
                  task.completed ? 'Mark not completed' : 'Mark completed',
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _content(
    VelvetScope scope,
    TaskItemDto task,
    ColorScheme s,
    DateTime now,
    String today,
    String? listName,
  ) {
    return ListView(
      padding: const EdgeInsets.fromLTRB(16, 0, 16, 24),
      children: [
        Align(
          alignment: Alignment.centerLeft,
          child: TextButton.icon(
            onPressed: _isSubtask ? null : _move,
            iconAlignment: IconAlignment.end,
            icon: _isSubtask
                ? const SizedBox.shrink()
                : const Icon(Icons.arrow_drop_down),
            label: Text(listName ?? 'My Tasks'),
          ),
        ),
        ListenableBuilder(
          listenable: _titleFocus,
          builder: (context, _) => TextField(
            controller: _title,
            focusNode: _titleFocus,
            readOnly: _title.readOnly,
            minLines: 1,
            maxLines: null,
            textCapitalization: TextCapitalization.sentences,
            style: const TextStyle(fontSize: 24, fontWeight: FontWeight.w500),
            decoration: const InputDecoration(
              hintText: 'Title',
              border: InputBorder.none,
            ),
          ),
        ),
        _Row(
          icon: Icons.notes,
          child: ListenableBuilder(
            listenable: _detailsFocus,
            builder: (context, _) => TextField(
              controller: _details,
              focusNode: _detailsFocus,
              readOnly: _details.readOnly,
              minLines: 1,
              maxLines: null,
              textCapitalization: TextCapitalization.sentences,
              decoration: const InputDecoration(
                hintText: 'Add details',
                border: InputBorder.none,
              ),
            ),
          ),
        ),
        if (_repeat == null)
          _Row(
            icon: deadlineIcon,
            child: _deadline == null
                ? _Prompt('Add deadline', _pickDeadline)
                : _Chip(
                    deadlineLabel(_deadline!, now, tz.local),
                    overdue: _deadline!.compareTo(todayYmd(now, tz.local)) < 0,
                    onTap: _pickDeadline,
                    onClear: () => setState(() => _deadline = null),
                    clearTooltip: 'Clear deadline',
                  ),
          ),
        _Row(
          icon: Icons.schedule,
          child: _when == null
              ? _Prompt('Add date/time', _pickDate)
              : _Chip(
                  whenLabel(_when!, now, tz.local),
                  overdue: task.overdue && _when == task.when,
                  onTap: _pickDate,
                  onClear: () => setState(() {
                    _when = null;
                    _repeat = null;
                    _nag = null;
                  }),
                  clearTooltip: 'Clear date',
                ),
        ),
        // A repeat Velvet can't show as its own rule (Taskwarrior's `every
        // monday`): a line, not a chip, so nothing edits or ends it here.
        if (_repeat == null && task.repeatText != null)
          _Row(icon: Icons.repeat, child: Text('Repeats: ${task.repeatText}')),
        if (_repeat != null)
          _Row(
            icon: Icons.repeat,
            child: _Chip(
              repeatLabel(_repeat!, whenToParts(_when, now, tz.local).ymd),
              onTap: _pickDate,
              onClear: () => setState(() => _repeat = null),
              clearTooltip: 'End repeating',
            ),
          ),
        if (_nag != null)
          _Row(
            icon: nagIcon,
            child: _Chip(
              nagLabel(_nag!),
              onTap: _pickDate,
              onClear: () => setState(() => _nag = null),
              clearTooltip: 'Stop reminding',
            ),
          ),
        _Row(
          icon: Icons.outlined_flag,
          label: 'Priority',
          child: _PriorityChoices(
            value: _priority,
            onChanged: (p) => setState(() => _priority = p),
          ),
        ),
        _Row(
          icon: Icons.tag,
          label: 'Tags',
          child: _tags.isEmpty
              ? _Prompt('Add tags', _pickTags)
              : Wrap(
                  spacing: 6,
                  runSpacing: 4,
                  children: [
                    for (final t in _tags)
                      OutlinedInputChip(
                        key: ValueKey(t),
                        label: '#$t',
                        semanticsLabel: 'Tag $t',
                        onPressed: () => _leave(tag: t),
                        onDeleted: () => _setTag(t, false),
                        deleteButtonTooltipMessage: 'Remove tag $t',
                      ),
                    ActionChip(
                      label: const Text('Add tags'),
                      labelStyle: TextStyle(
                        fontSize: 14,
                        fontWeight: FontWeight.w400,
                        color: s.onSurfaceVariant,
                      ),
                      backgroundColor: Colors.transparent,
                      side: BorderSide(color: s.outlineVariant),
                      visualDensity: VisualDensity.compact,
                      onPressed: _pickTags,
                    ),
                  ],
                ),
        ),
        if (_repeat == null && !_isSubtask) ..._subtasks(scope, task, today),
      ],
    );
  }

  List<Widget> _subtasks(VelvetScope scope, TaskItemDto task, String today) {
    return [
      ListenableBuilder(
        listenable: scope.views,
        builder: (context, _) {
          var subs = const <TaskItemDto>[];
          try {
            subs = scope.views
                .viewOf(task.list)
                .open
                .where((n) => n.task.id == task.id)
                .expand((n) => n.subtasks)
                .toList();
          } on VelvetException {
            // The list is gone; show none.
          }
          return Column(
            children: [
              for (final sub in subs) TaskRow(sub, key: ValueKey(sub.id)),
              _Row(
                icon: Icons.subdirectory_arrow_right,
                child: _Prompt(
                  'Add subtasks',
                  () => showAddTaskSheet(context, task.list, parent: task.id),
                ),
              ),
            ],
          );
        },
      ),
    ];
  }
}

class _Row extends StatelessWidget {
  const _Row({required this.icon, this.label, required this.child});

  final IconData icon;

  /// What a screen reader says for the icon, where the child doesn't say it.
  final String? label;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 4),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.center,
        children: [
          SizedBox(
            width: 40,
            child: Icon(
              icon,
              semanticLabel: label,
              color: Theme.of(context).colorScheme.onSurfaceVariant,
            ),
          ),
          Expanded(child: child),
        ],
      ),
    );
  }
}

/// None, Low, Medium and High, with one of the user's own (Taskwarrior) while
/// the task has it: Velvet doesn't set those.
class _PriorityChoices extends StatelessWidget {
  const _PriorityChoices({required this.value, required this.onChanged});

  final String? value;
  final ValueChanged<String?> onChanged;

  @override
  Widget build(BuildContext context) {
    final s = Theme.of(context).colorScheme;
    final own = value;
    return Wrap(
      spacing: 6,
      runSpacing: 4,
      children: [
        for (final (p, label) in [
          (null, 'None'),
          ...priorities,
          if (own != null && isOwnPriority(own)) (own, own),
        ])
          _choice(s, p, label),
      ],
    );
  }

  Widget _choice(ColorScheme s, String? p, String label) {
    final selected = p == value;
    final color = p == null ? s.primary : priorityColor(s, p);
    return ChoiceChip(
      label: Text(label, overflow: TextOverflow.ellipsis),
      labelStyle: TextStyle(
        fontSize: 14,
        fontWeight: FontWeight.w400,
        color: selected ? color : s.onSurface,
      ),
      labelPadding: const EdgeInsets.symmetric(horizontal: 4),
      selected: selected,
      showCheckmark: false,
      backgroundColor: Colors.transparent,
      selectedColor: color.withValues(alpha: 0.12),
      side: BorderSide(color: selected ? color : s.outlineVariant),
      visualDensity: VisualDensity.compact,
      onSelected: (_) => onChanged(p),
    );
  }
}

class _Prompt extends StatelessWidget {
  const _Prompt(this.text, this.onTap);

  final String text;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return InkWell(
      onTap: onTap,
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 14),
        child: Text(
          text,
          style: TextStyle(
            fontSize: 16,
            color: Theme.of(context).colorScheme.onSurfaceVariant,
          ),
        ),
      ),
    );
  }
}

class _Chip extends StatelessWidget {
  const _Chip(
    this.label, {
    required this.onTap,
    required this.onClear,
    required this.clearTooltip,
    this.overdue = false,
  });

  final String label;
  final VoidCallback onTap;
  final VoidCallback onClear;
  final String clearTooltip;
  final bool overdue;

  @override
  Widget build(BuildContext context) {
    return Align(
      alignment: Alignment.centerLeft,
      child: OutlinedInputChip(
        label: label,
        onPressed: onTap,
        onDeleted: onClear,
        deleteButtonTooltipMessage: clearTooltip,
        overdue: overdue,
      ),
    );
  }
}
