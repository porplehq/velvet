import 'package:flutter/material.dart';
import 'package:go_router/go_router.dart';

import '../../rust/api/types.dart';
import '../../state/tab_id.dart';
import '../lists/reorder_lists_sheet.dart';
import '../scope.dart';
import '../task/add_task_sheet.dart';
import 'agenda_page.dart';
import 'list_page.dart';
import 'settings_button.dart';
import 'sync_indicator.dart';

/// Tab 0 is the Agenda, tab 1 Starred, then one tab per list in the engine's
/// order, then "New list", which is a button that looks like a tab, not a
/// page. Settings keep tabs by id (`tabIdOf`), never by position.
class HomeScreen extends StatefulWidget {
  const HomeScreen({super.key});

  @override
  State<HomeScreen> createState() => _HomeScreenState();
}

// Selection sentinels: the Agenda and Starred tabs, and "nothing chosen yet".
final Object _agendaTab = Object();
final Object _starredTab = Object();
final Object _firstList = Object();

/// The pages before the lists': the Agenda and Starred.
const _fixed = 2;

class _HomeScreenState extends State<HomeScreen> with TickerProviderStateMixin {
  /// The pages: the Agenda, Starred, then one per list. "New list" is not a
  /// page.
  TabController? _pager;

  /// The tab bar: the pages' tabs plus the "New list" button-tab at the end.
  TabController? _bar;
  Object _selected = _firstList;
  bool _opening = false;
  List<ListSummaryDto> _lists = const [];

  /// The tab to open on, until one is selected. It stays while its list is
  /// missing (shown as the first list): the lists may still be on their way.
  String? _startTab;
  bool _started = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_started) return;
    _started = true;
    final settings = VelvetScope.of(context).settings;
    _startTab = askedTab.value ?? settings.startList ?? settings.lastList;
    askedTab
      ..value = null
      ..addListener(_showAsked);
    // Android stopped the app with the add sheet open.
    if (settings.addDraft != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted || addTaskSheetOpen) return;
        showAddTaskSheet(context, const ListKeyDto.myTasks());
      });
    }
  }

  void _showAsked() {
    final tab = askedTab.value;
    if (tab == null) return;
    askedTab.value = null;
    setState(() => _startTab = tab);
  }

  /// Selects a tab ([_agendaTab], [_starredTab] or a list's key) and
  /// remembers it.
  void _select(Object tab) {
    VelvetScope.of(context).settings.lastList = identical(tab, _agendaTab)
        ? agendaTabId
        : tabIdOf(tab is ListKeyDto ? tab : null);
    setState(() {
      _startTab = null;
      _selected = tab;
    });
  }

  /// The selected list was renamed: a setting that names it follows.
  void _renamed(ListKeyDto from, ListKeyDto to) {
    final settings = VelvetScope.of(context).settings;
    if (settings.startList == tabIdOf(from)) settings.startList = tabIdOf(to);
    _select(to);
  }

  @override
  void dispose() {
    askedTab.removeListener(_showAsked);
    _pager?.dispose();
    _bar?.dispose();
    super.dispose();
  }

  int _indexOf(List<ListSummaryDto> lists) {
    if (_startTab case final start?) {
      if (start == agendaTabId) return 0;
      if (start == starredTabId) return 1;
      final i = lists.indexWhere((l) => tabIdOf(l.key) == start);
      if (i >= 0) return i + _fixed;
    }
    if (identical(_selected, _agendaTab)) return 0;
    if (identical(_selected, _starredTab)) return 1;
    if (_selected is ListKeyDto) {
      final i = lists.indexWhere((l) => l.key == _selected);
      if (i >= 0) return i + _fixed;
    }
    // The first list, or Starred when there is none.
    return lists.isEmpty ? 1 : _fixed;
  }

  /// The tab at page [i]: [_agendaTab], [_starredTab] or a list's key.
  Object _tabAt(int i) => i == 0
      ? _agendaTab
      : i == 1 || i - _fixed >= _lists.length
      ? _starredTab
      : _lists[i - _fixed].key;

  /// Keeps both controllers matching the lists and the selection.
  void _ensureControllers(List<ListSummaryDto> lists) {
    final n = lists.length + _fixed;
    final index = _indexOf(lists);
    final pager = _pager;
    if (pager != null && pager.length == n) {
      if (pager.index != index) {
        // Same count, different lists (reordered, replaced): follow the
        // selected list, not the old position.
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (!mounted) return;
          final i = _indexOf(_lists);
          if (i >= _pager!.length) return;
          _pager!.index = i;
          _bar!.index = i;
        });
      }
      return;
    }
    final oldPager = _pager, oldBar = _bar;
    oldPager?.removeListener(_onPage);
    oldBar?.removeListener(_onBar);
    _pager = TabController(length: n, vsync: this, initialIndex: index)
      ..addListener(_onPage);
    _bar = TabController(length: n + 1, vsync: this, initialIndex: index)
      ..addListener(_onBar);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      oldPager?.dispose();
      oldBar?.dispose();
    });
  }

  void _onPage() {
    final i = _pager!.index;
    if (_bar!.index != i) _bar!.animateTo(i);
    final next = _tabAt(i);
    if (next != _selected) _select(next);
  }

  void _onBar() {
    final bar = _bar!, pager = _pager!;
    final j = bar.index;
    if (j == bar.length - 1) {
      // "New list" is a button: put the tab back and open the screen.
      if (_opening) return;
      _opening = true;
      WidgetsBinding.instance.addPostFrameCallback((_) async {
        if (!mounted) return;
        bar.index = pager.index;
        await _openNewList();
        _opening = false;
      });
    } else if (j != pager.index) {
      pager.animateTo(j);
    }
  }

  Future<void> _openNewList() async {
    final scope = VelvetScope.of(context);
    final key = await context.push<ListKeyDto>('/lists/new');
    if (key == null || !mounted) return;
    scope.views.refresh();
    _select(key);
  }

  Future<void> _reorderLists() async {
    final key = await showReorderListsSheet(context);
    if (key == null || !mounted) return;
    _select(key);
  }

  @override
  Widget build(BuildContext context) {
    final scope = VelvetScope.of(context);
    return ListenableBuilder(
      listenable: scope.views,
      builder: (context, _) {
        final lists = _lists = scope.views.lists;
        _ensureControllers(lists);
        final bar = _bar!, pager = _pager!;
        final s = Theme.of(context).colorScheme;
        return Scaffold(
          body: SafeArea(
            bottom: false,
            child: Column(
              children: [
                SizedBox(
                  height: 64,
                  child: Stack(
                    alignment: Alignment.center,
                    children: [
                      Semantics(
                        header: true,
                        child: const Text(
                          'Tasks',
                          style: TextStyle(
                            fontSize: 22,
                            fontWeight: FontWeight.w500,
                          ),
                        ),
                      ),
                      const Align(
                        alignment: AlignmentDirectional.centerStart,
                        child: Padding(
                          padding: EdgeInsetsDirectional.only(start: 16),
                          child: SyncIcon(),
                        ),
                      ),
                      Align(
                        alignment: AlignmentDirectional.centerEnd,
                        child: Padding(
                          padding: const EdgeInsets.only(right: 16),
                          child: Row(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              IconButton(
                                tooltip: 'Search',
                                onPressed: () => context.push('/search'),
                                icon: const Icon(Icons.search),
                              ),
                              const SizedBox(width: 4),
                              const SettingsButton(),
                            ],
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
                const SyncError(),
                TabBar(
                  controller: bar,
                  isScrollable: true,
                  tabs: [
                    const Tab(
                      height: 48,
                      child: Icon(Icons.event, semanticLabel: 'Agenda'),
                    ),
                    const Tab(
                      height: 48,
                      child: Icon(Icons.star, semanticLabel: 'Starred'),
                    ),
                    for (var i = 0; i < lists.length; i++)
                      _ListTab(
                        lists[i],
                        selected: bar.index == i + _fixed,
                        onLongPress: _reorderLists,
                      ),
                    const Tab(
                      height: 48,
                      child: Row(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          Icon(Icons.add, size: 20),
                          SizedBox(width: 8),
                          Text('New list'),
                        ],
                      ),
                    ),
                  ],
                ),
                Expanded(
                  child: TabBarView(
                    controller: pager,
                    children: [
                      const AgendaPage(),
                      const StarredPage(),
                      for (final l in lists)
                        ListPage(
                          l.key,
                          key: ValueKey(l.key),
                          onListChanged: (k) => _renamed(l.key, k),
                        ),
                    ],
                  ),
                ),
              ],
            ),
          ),
          // No adding on the Agenda: a new task needs a list.
          floatingActionButton: identical(_tabAt(pager.index), _agendaTab)
              ? null
              : FloatingActionButton(
                  tooltip: 'Create new task',
                  backgroundColor: s.primaryContainer,
                  foregroundColor: s.onPrimaryContainer,
                  onPressed: () {
                    final tab = _tabAt(pager.index);
                    scope.actions.newTask(
                      context,
                      tab is ListKeyDto ? tab : null,
                    );
                  },
                  child: const Icon(Icons.add),
                ),
        );
      },
    );
  }
}

class _ListTab extends StatelessWidget {
  const _ListTab(
    this.list, {
    required this.selected,
    required this.onLongPress,
  });

  final ListSummaryDto list;
  final bool selected;
  final VoidCallback onLongPress;

  @override
  Widget build(BuildContext context) {
    final s = Theme.of(context).colorScheme;
    return Tab(
      height: 48,
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onLongPress: onLongPress,
        child: Semantics(
          label:
              '${list.name}, ${list.openCount} active '
              '${list.openCount == 1 ? 'task' : 'tasks'}',
          excludeSemantics: true,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 180),
                child: Text(
                  list.name,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                ),
              ),
              if (!selected && list.openCount > 0) ...[
                const SizedBox(width: 8),
                Container(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 8,
                    vertical: 2,
                  ),
                  decoration: BoxDecoration(
                    color: s.surfaceContainerHighest,
                    borderRadius: BorderRadius.circular(12),
                  ),
                  child: Text(
                    '${list.openCount}',
                    style: TextStyle(fontSize: 13, color: s.onSurface),
                  ),
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}
