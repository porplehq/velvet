import 'dart:async';

import 'package:dynamic_color/dynamic_color.dart';
import 'package:flutter/material.dart';
import 'package:go_router/go_router.dart';
import 'package:timezone/timezone.dart' as tz;

import '../../account/account_service.dart';
import '../../account/signin.dart' show changesReport;
import '../../platform/platform_info.dart';
import '../../reminders/permissions.dart' show androidPermissions;
import '../../rust/api/types.dart';
import '../../state/settings.dart';
import '../../state/sync_controller.dart';
import '../../state/tab_id.dart';
import '../../util/date_labels.dart';
import '../../util/host.dart';
import '../../util/versions.dart';
import '../account/account_screen.dart' show ResendEmail, removeDeviceData;
import '../account/key_panel.dart' show CancelRotation, rotationPending;
import '../account/password_prompt.dart' show passwordErrorText;
import '../account/sign_in_flow.dart';
import '../account/subscription_panel.dart' show SubscriptionOffer;
import '../common/inline_error.dart';
import '../common/run_command.dart';
import '../common/undo_snackbar.dart';
import '../home/sync_indicator.dart' show needsAction, syncText;
import '../onboarding/mismatch_choices.dart';
import '../error_text.dart';
import '../scope.dart';
import '../theme.dart';
import 'export.dart';
import 'instant_sync_row.dart';

/// Where Velvet's source lives (the AGPL's offer of source).
final sourceUrl = Uri.parse('https://github.com/porplehq/velvet');

/// Porple LLC, who makes Velvet.
final porpleUrl = Uri.parse('https://porple.software');

String _plural(int n, String one) => '$n $one${n == 1 ? '' : 's'}';

/// The web's wording for an import report.
String importReportText(ImportReportDto r) {
  final summary =
      '${_plural(r.listsCreated, 'list')} created, '
      '${_plural(r.tasksCreated, 'task')} created, '
      '${_plural(r.tasksUpdated, 'task')} updated, ${r.skipped} skipped';
  return r.repeats.isEmpty
      ? summary
      : '$summary\nRe-create these repeats by hand: ${r.repeats.join(', ')}';
}

/// What importing a Taskwarrior export would do: the counts, the unreadable
/// entries collapsed, and Import (off when nothing is new) or Cancel.
class _TwPreviewDialog extends StatelessWidget {
  const _TwPreviewDialog({required this.preview});
  final TwImportPreviewDto preview;

  @override
  Widget build(BuildContext context) {
    final p = preview;
    return AlertDialog(
      title: const Text('Import Taskwarrior JSON'),
      content: SingleChildScrollView(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              '${p.newTasks} new, ${p.alreadyPresent} already here, '
              '${p.unreadable.length} unreadable',
            ),
            if (p.unreadable.isNotEmpty)
              ExpansionTile(
                tilePadding: EdgeInsets.zero,
                title: const Text('Unreadable'),
                children: [for (final u in p.unreadable) Text(u)],
              ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context, false),
          child: const Text('Cancel'),
        ),
        TextButton(
          onPressed: p.newTasks == 0
              ? null
              : () => Navigator.pop(context, true),
          child: const Text('Import'),
        ),
      ],
    );
  }
}

/// A settings row: the text starts at 72dp (under the app-bar title), the
/// title in medium weight; an [icon] sits in the 72dp leading slot.
class SettingsTile extends StatelessWidget {
  const SettingsTile({
    super.key,
    required this.title,
    this.subtitle,
    this.icon,
    this.onTap,
    this.enabled = true,
    this.trailing,
  });

  final String title;
  final String? subtitle;
  final IconData? icon;
  final VoidCallback? onTap;
  final bool enabled;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) {
    return ListTile(
      enabled: enabled,
      contentPadding: const EdgeInsetsDirectional.only(start: 16, end: 16),
      minLeadingWidth: 40,
      horizontalTitleGap: 16,
      leading: SizedBox(width: 40, child: icon == null ? null : Icon(icon)),
      title: Text(title, style: const TextStyle(fontWeight: FontWeight.w500)),
      subtitle: subtitle == null ? null : Text(subtitle!),
      trailing: trailing,
      onTap: onTap,
    );
  }
}

class SettingsScreen extends StatefulWidget {
  const SettingsScreen({super.key});

  @override
  State<SettingsScreen> createState() => _SettingsScreenState();
}

String movedText(String host) =>
    'Your server moved to $host. Velvet now syncs there.';

class _SettingsScreenState extends State<SettingsScreen> {
  bool _busy = false;

  /// "0.7.0 (6)"; null until read (or when the platform can't say).
  String? _version;

  /// "0.7.0", to compare with [_serverVersion].
  String? _versionName;

  /// The signed-in server's version; null when local-only, signed out, or
  /// the server can't be reached.
  String? _serverVersion;

  /// The device offers wallpaper colours (Android 12 and later).
  bool _hasWallpaperColors = false;

  @override
  void initState() {
    super.initState();
    unawaited(_readAbout());
    unawaited(_readWallpaperColors());
    // A move found since Settings was last open is told once, here.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final host = VelvetScope.of(context).sync.takeMovedNotice();
      if (host != null) {
        showNote(ScaffoldMessenger.of(context), movedText(host));
      }
    });
  }

  Future<void> _readWallpaperColors() async {
    try {
      final palette = await DynamicColorPlugin.getCorePalette();
      if (mounted) setState(() => _hasWallpaperColors = palette != null);
    } on Object {
      // None to offer; the switch stays out.
    }
  }

  Future<void> _readAbout() async {
    // Dependencies aren't readable in initState; the scope is stable.
    await Future<void>.value();
    if (!mounted) return;
    final scope = VelvetScope.of(context);
    try {
      final v = await scope.platform.version();
      if (mounted) {
        setState(() {
          _version = '${v.name} (${v.code})';
          _versionName = v.name;
        });
      }
    } on Object {
      // No version to show; the tile stays out.
    }
    if (scope.settings.mode != DeviceMode.synced) return;
    try {
      final a = await scope.accounts.account();
      if (a == null || !a.signedIn) return;
      final info = await scope.accounts.serverInfo(a.server);
      if (mounted) setState(() => _serverVersion = info.version);
    } on Object {
      // Offline: no Server tile.
    }
  }

  @override
  Widget build(BuildContext context) {
    final scope = VelvetScope.of(context);
    final page = cardColor(Theme.of(context).colorScheme);
    return Scaffold(
      backgroundColor: page,
      appBar: AppBar(backgroundColor: page, title: const Text('Settings')),
      body: ListenableBuilder(
        listenable: Listenable.merge([scope.settings, scope.sync]),
        builder: (context, _) {
          final synced = scope.settings.mode == DeviceMode.synced;
          return ListView(
            children: [
              if (synced) const SyncSection() else ..._localSection(scope),
              const SizedBox(height: 16),
              ..._reminders(scope),
              ..._theme(scope),
              _startList(scope),
              const SizedBox(height: 16),
              ..._data(scope),
              const SizedBox(height: 16),
              SettingsTile(
                title: 'Permissions',
                subtitle: androidPermissions
                    ? 'Notifications and alarms'
                    : 'Notifications',
                onTap: scope.hooks.onOpenPermissions,
              ),
              const SizedBox(height: 16),
              ..._about(scope),
            ],
          );
        },
      ),
    );
  }

  // ---- Sync ----

  List<Widget> _localSection(VelvetScope scope) => [
    SettingsTile(
      title: 'Turn on sync',
      subtitle: 'Sync is off on this device. Your tasks are stored only here.',
      onTap: () => _turnOn(context),
    ),
  ];

  /// As on Welcome: create an account, sign in, or use a code.
  Future<void> _turnOn(BuildContext context) async {
    final go = await showDialog<String>(
      context: context,
      builder: (context) => SimpleDialog(
        title: const Text('Turn on sync'),
        children: [
          SimpleDialogOption(
            onPressed: () => Navigator.pop(context, '/settings/signup'),
            child: const Text('Create account'),
          ),
          SimpleDialogOption(
            onPressed: () => Navigator.pop(context, '/settings/signin'),
            child: const Text('Sign in'),
          ),
          SimpleDialogOption(
            onPressed: () => Navigator.pop(context, '/settings/code'),
            child: const Text('Set up with a code'),
          ),
        ],
      ),
    );
    if (go != null && context.mounted) unawaited(context.push(go));
  }

  // ---- Reminders and theme ----

  List<Widget> _reminders(VelvetScope scope) {
    final minutes = scope.settings.reminderMinutes;
    final label = minutes == null
        ? 'Off'
        : MaterialLocalizations.of(context).formatTimeOfDay(
            TimeOfDay(hour: minutes ~/ 60, minute: minutes % 60),
          );
    return [
      SettingsTile(
        title: 'Reminder time for tasks without a time',
        subtitle: label,
        onTap: () => _pickReminder(scope),
      ),
    ];
  }

  Future<void> _pickReminder(VelvetScope scope) async {
    final current = scope.settings.reminderMinutes;
    final choice = await showDialog<String>(
      context: context,
      builder: (context) => SimpleDialog(
        title: const Text('Reminder time for tasks without a time'),
        children: [
          SimpleDialogOption(
            onPressed: () => Navigator.pop(context, 'time'),
            child: const Text('Choose a time'),
          ),
          SimpleDialogOption(
            onPressed: () => Navigator.pop(context, 'off'),
            child: const Text('Off'),
          ),
        ],
      ),
    );
    if (!mounted || choice == null) return;
    if (choice == 'off') {
      scope.settings.reminderMinutes = null;
      return;
    }
    final base = current ?? defaultReminderMinutes;
    final t = await showTimePicker(
      context: context,
      initialTime: TimeOfDay(hour: base ~/ 60, minute: base % 60),
    );
    if (t != null) scope.settings.reminderMinutes = t.hour * 60 + t.minute;
  }

  List<Widget> _theme(VelvetScope scope) {
    String name(ThemeChoice c) => switch (c) {
      ThemeChoice.system => 'System default',
      ThemeChoice.light => 'Light',
      ThemeChoice.dark => 'Dark',
    };
    return [
      SettingsTile(
        title: 'Theme',
        subtitle: name(scope.settings.theme),
        onTap: () async {
          final picked = await showDialog<ThemeChoice>(
            context: context,
            builder: (context) => SimpleDialog(
              title: const Text('Theme'),
              children: [
                for (final c in ThemeChoice.values)
                  SimpleDialogOption(
                    onPressed: () => Navigator.pop(context, c),
                    child: Text(name(c)),
                  ),
              ],
            ),
          );
          if (picked != null) scope.settings.theme = picked;
        },
      ),
      if (_hasWallpaperColors)
        SettingsTile(
          title: 'Wallpaper colors',
          subtitle: "Use your wallpaper's colors instead of Velvet's",
          trailing: Switch(
            value: scope.settings.wallpaperColors,
            onChanged: (on) => scope.settings.wallpaperColors = on,
          ),
          onTap: () =>
              scope.settings.wallpaperColors = !scope.settings.wallpaperColors,
        ),
    ];
  }

  // ---- The list to open on ----

  Widget _startList(VelvetScope scope) {
    const last = 'Last opened list';
    final start = scope.settings.startList;
    final lists = scope.views.lists;
    String name() {
      if (start == null) return last;
      if (start == agendaTabId) return 'Agenda';
      if (start == starredTabId) return 'Starred';
      for (final l in lists) {
        if (tabIdOf(l.key) == start) return l.name;
      }
      return 'A list that no longer exists';
    }

    return SettingsTile(
      title: 'Open on',
      subtitle: name(),
      onTap: () async {
        final picked = await showDialog<({String? tab})>(
          context: context,
          builder: (context) => SimpleDialog(
            title: const Text('Open on'),
            children: [
              for (final (tab, label) in [
                (null, last),
                (agendaTabId, 'Agenda'),
                (starredTabId, 'Starred'),
                for (final l in lists) (tabIdOf(l.key), l.name),
              ])
                SimpleDialogOption(
                  onPressed: () => Navigator.pop(context, (tab: tab)),
                  child: Text(label),
                ),
            ],
          ),
        );
        if (picked != null) scope.settings.startList = picked.tab;
      },
    );
  }

  // ---- About ----

  Widget _versionsDiffer(OlderSide older) {
    final s = Theme.of(context).colorScheme;
    return ListTileTheme.merge(
      tileColor: s.errorContainer,
      textColor: s.onErrorContainer,
      iconColor: s.onErrorContainer,
      child: SettingsTile(
        icon: Icons.warning_amber,
        title: 'The app and the server are on different versions',
        subtitle: older == OlderSide.app
            ? 'Update the app.'
            : 'The server needs an update.',
      ),
    );
  }

  Future<void> _open(VelvetScope scope, Uri url) async {
    final messenger = ScaffoldMessenger.of(context);
    try {
      await scope.io.openUrl(url);
    } on Object {
      showNote(messenger, "Couldn't open the browser");
    }
  }

  List<Widget> _about(VelvetScope scope) => [
    SettingsTile(
      icon: Icons.info_outline,
      title: 'A Porple Product',
      subtitle: '© 2026 Porple LLC',
      onTap: () => _open(scope, porpleUrl),
    ),
    if (_version case final v?) SettingsTile(title: 'Version', subtitle: v),
    SettingsTile(title: 'Build', subtitle: shortCommit()),
    if (_serverVersion case final v?)
      SettingsTile(title: 'Server', subtitle: v),
    if ((_versionName, _serverVersion) case (final app?, final server?))
      if (olderSide(app, server) case final older?) _versionsDiffer(older),
    SettingsTile(
      icon: Icons.code,
      title: 'Source code',
      subtitle: sourceUrl.toString(),
      onTap: () => _open(scope, sourceUrl),
    ),
    // Apple wants it in the app too (App Review guideline 5.1.1(i)).
    SettingsTile(
      icon: Icons.privacy_tip_outlined,
      title: 'Privacy policy',
      onTap: () =>
          _open(scope, Uri.parse('https://get.velvettasks.app/privacy')),
    ),
    SettingsTile(
      icon: Icons.description_outlined,
      title: 'Open-source licenses',
      onTap: () => showLicensePage(
        context: context,
        applicationName: 'Velvet',
        applicationLegalese: '© 2026 Porple LLC\nAGPL-3.0-only',
      ),
    ),
  ];

  // ---- Data ----

  List<Widget> _data(VelvetScope scope) => [
    SettingsTile(
      icon: Icons.file_upload_outlined,
      title: 'Import Google Tasks',
      subtitle: 'From a Google Takeout .json file',
      enabled: !_busy,
      onTap: () => _import(scope),
    ),
    SettingsTile(
      icon: Icons.file_upload_outlined,
      title: 'Import Taskwarrior JSON',
      subtitle: 'From a Taskwarrior export',
      enabled: !_busy,
      onTap: () => _importTaskwarrior(scope),
    ),
    SettingsTile(
      icon: Icons.file_download_outlined,
      title: 'Velvet backup',
      subtitle: 'Export all tasks as a .json file',
      enabled: !_busy,
      onTap: () => _export(scope),
    ),
    SettingsTile(
      icon: Icons.file_download_outlined,
      title: 'Taskwarrior JSON',
      subtitle: 'Export all tasks for Taskwarrior',
      enabled: !_busy,
      onTap: () => _export(scope, taskwarrior: true),
    ),
  ];

  /// Pick a Taskwarrior export, show what it would add, and add it on "Import".
  Future<void> _importTaskwarrior(VelvetScope scope) async {
    final messenger = ScaffoldMessenger.of(context);
    setState(() => _busy = true);
    try {
      final String? json;
      try {
        json = await scope.io.pickJson();
      } on Object {
        showNote(messenger, "Couldn't open that file");
        return;
      }
      if (json == null) return;
      final preview = await runCommand(
        scope,
        CommandDto.previewTaskwarriorImport(json: json),
        failed: (f) => showNote(messenger, failureSentence(f)),
      );
      if (preview is! CommandOutputDto_TwPreview || !mounted) return;
      final p = preview.field0;
      final go = await showDialog<bool>(
        context: context,
        builder: (context) => _TwPreviewDialog(preview: p),
      );
      if (go != true) return;
      final out = await runCommand(
        scope,
        CommandDto.importTaskwarrior(json: json),
        failed: (f) => showNote(messenger, failureSentence(f)),
      );
      if (out is CommandOutputDto_TwPreview) {
        showNote(messenger, 'Added ${_plural(out.field0.newTasks, 'task')}');
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _import(VelvetScope scope) async {
    final messenger = ScaffoldMessenger.of(context);
    setState(() => _busy = true);
    try {
      final String? json;
      try {
        json = await scope.io.pickJson();
      } on Object {
        showNote(messenger, "Couldn't open that file");
        return;
      }
      if (json == null) return;
      final out = await runCommand(
        scope,
        CommandDto.importGoogle(json: json),
        failed: (_) => showNote(messenger, "Couldn't import that file"),
      );
      if (out is CommandOutputDto_Import) {
        showNote(messenger, importReportText(out.field0));
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _export(VelvetScope scope, {bool taskwarrior = false}) async {
    final messenger = ScaffoldMessenger.of(context);
    setState(() => _busy = true);
    try {
      await exportTasks(scope, messenger, taskwarrior: taskwarrior);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }
}

/// Settings → Sync on a device with an account:
/// the status and Sync now, what to do about a status that needs it, and who
/// is signed in with "Account and devices". Signed out: Sign in again (to the
/// same account), use Velvet on this device only, or remove this device's
/// data. The port of the web's `SyncedPanel`. Changing server is signing out
/// and signing in elsewhere.
class SyncSection extends StatefulWidget {
  const SyncSection({super.key});

  @override
  State<SyncSection> createState() => _SyncSectionState();
}

class _SyncSectionState extends State<SyncSection> {
  AccountState? _account;
  bool _loaded = false;

  /// The status an offer is for: kept while a later sync runs (each fails
  /// the same way until the person chooses), so an open confirmation stays.
  SyncStatus? _settled;
  SyncController? _sync;
  AppSettings? _settings;
  int _reads = 0;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final scope = VelvetScope.of(context);
    if (scope.sync != _sync) {
      _sync?.removeListener(_changed);
      _sync = scope.sync..addListener(_changed);
      _settled = scope.sync.status;
    }
    if (scope.settings != _settings) {
      _settings?.removeListener(_changed);
      _settings = scope.settings..addListener(_changed);
    }
    if (!_loaded) unawaited(_read());
  }

  @override
  void dispose() {
    _sync?.removeListener(_changed);
    _settings?.removeListener(_changed);
    super.dispose();
  }

  /// Every change of session comes with a sync status or a setting.
  void _changed() {
    final status = _sync?.status;
    if (status != null && status != SyncStatus.syncing) _settled = status;
    unawaited(_read());
  }

  Future<void> _read() async {
    final n = ++_reads;
    AccountState? a;
    try {
      a = await VelvetScope.of(context).accounts.account();
    } on Object {
      a = null;
    }
    if (!mounted || n != _reads) return;
    setState(() {
      _account = a;
      _loaded = true;
    });
  }

  @override
  Widget build(BuildContext context) {
    final scope = VelvetScope.of(context);
    final sync = scope.sync;
    final last = sync.lastSynced;
    final since = last == null
        ? 'Not synced yet'
        : 'Last synced ${relativeTime(last.millisecondsSinceEpoch, scope.clock.now().millisecondsSinceEpoch, tz.local)}';
    final status = sync.status == SyncStatus.local
        ? SyncStatus.idle
        : sync.status;
    final account = _account;
    final signedIn = account != null && account.signedIn;
    final offer = _offer(account);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        SettingsTile(
          title: syncText(
            status,
            restored: scope.settings.serverRestored ?? false,
            message: sync.message,
          ),
          subtitle: since,
        ),
        if (offer != null)
          Padding(
            padding: const EdgeInsetsDirectional.fromSTEB(72, 0, 16, 8),
            child: offer,
          ),
        SettingsTile(
          icon: Icons.sync,
          title: 'Sync now',
          enabled: sync.status != SyncStatus.syncing,
          onTap: () => sync.syncNow(),
        ),
        if (signedIn)
          SettingsTile(
            icon: Icons.manage_accounts_outlined,
            title: 'Account and devices',
            subtitle:
                'Signed in as ${account.email} on ${hostOf(account.server)}',
            onTap: () => context.push('/settings/account'),
          ),
        if (signedIn && scope.push != null) InstantSyncRow(scope.push!),
        if (_loaded && !signedIn) ...[
          SettingsTile(
            icon: Icons.login,
            title: 'Sign in',
            onTap: () => context.push('/settings/signin'),
          ),
          SettingsTile(
            icon: Icons.phone_android,
            title: 'Use on this device only',
            subtitle:
                'This device forgets the account and keeps every task, '
                'stored only here.',
            onTap: _localOnly,
          ),
          SettingsTile(
            icon: Icons.delete_outline,
            title: "Remove this device's data",
            onTap: () => removeDeviceData(
              context,
              pendingKey: account?.pendingKey ?? false,
              confirmLabel: 'Remove data',
            ),
          ),
        ],
      ],
    );
  }

  Future<void> _localOnly() async {
    final scope = VelvetScope.of(context);
    final messenger = ScaffoldMessenger.of(context);
    try {
      await scope.accounts.chooseLocalOnly();
    } on Object catch (e) {
      showNote(
        messenger,
        e is StateError
            ? "Couldn't switch to this device only. Try again."
            : passwordErrorText(e),
      );
    }
  }

  /// What the person can do about the status (nothing for most).
  Widget? _offer(AccountState? account) {
    final sync = _sync!;
    final settled = _settled;
    if (sync.mismatchOffer) {
      return _MismatchOffer(rejoin: account?.syncedBefore ?? false);
    }
    if (settled == null || !needsAction(settled) && !rotationPending(settled)) {
      return null;
    }
    return switch (settled) {
      SyncStatus.emailUnconfirmed when account != null => ResendEmail(
        email: account.email,
      ),
      SyncStatus.subscriptionRequired ||
      SyncStatus.subscriptionLapsed => const SubscriptionOffer(),
      SyncStatus.rotationInProgress ||
      SyncStatus.rotationUnfinished => const CancelRotation(),
      _ => null,
    };
  }
}

/// Runs one of the offers' account ops with a busy flag, its error inline.
mixin _Op<T extends StatefulWidget> on State<T> {
  bool busy = false;
  String? error;

  Future<R?> run<R>(Future<R> Function() op) async {
    setState(() {
      busy = true;
      error = null;
    });
    try {
      return await op();
    } on Object catch (e) {
      if (mounted) setState(() => error = passwordErrorText(e));
      return null;
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }
}

/// After a `history_mismatch`: "Use the server's tasks" (asks first: it drops
/// this device's unsynced changes), "Merge" (at once), and on a device that
/// synced with the account before "Add this device's changes".
class _MismatchOffer extends StatefulWidget {
  const _MismatchOffer({required this.rejoin});
  final bool rejoin;

  @override
  State<_MismatchOffer> createState() => _MismatchOfferState();
}

class _MismatchOfferState extends State<_MismatchOffer>
    with _Op<_MismatchOffer> {
  Future<void> _resolve(JoinModeDto mode) async {
    final scope = VelvetScope.of(context);
    final messenger = ScaffoldMessenger.of(context);
    final r = await run(() => scope.accounts.resolveSession(mode));
    final report = r == null ? null : changesReport(r.applied, r.leftOut);
    if (report != null) showNote(messenger, report);
  }

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        MismatchChoices(busy: busy, onChoose: _resolve, rejoin: widget.rejoin),
        if (error case final e?) InlineError(e),
      ],
    );
  }
}

/// [SignInFlow] opened from Settings: signing in again to this device's
/// account (its server fixed, its email filled), or, with no account,
/// [start] at the last used server. Done goes back to Settings. What it
/// opens on is read once: the sign-in stores the account before it ends.
class SettingsSignIn extends StatefulWidget {
  const SettingsSignIn(this.start, {super.key});

  final SignInStart start;

  @override
  State<SettingsSignIn> createState() => _SettingsSignInState();
}

class _SettingsSignInState extends State<SettingsSignIn> {
  late final AppSettings _settings = VelvetScope.of(context).settings;
  late final AccountRecord? _account = _settings.account;
  late final String? _server = _settings.serverUrl;

  @override
  Widget build(BuildContext context) => SignInFlow(
    start: _account == null ? widget.start : SignInStart.signIn,
    server: _server,
    email: _account?.email,
    fixedServer: _account != null && _server != null,
    onDone: (_) {
      if (context.canPop()) context.pop();
    },
  );
}
