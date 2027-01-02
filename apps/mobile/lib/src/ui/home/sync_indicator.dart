import 'package:flutter/material.dart';
import 'package:go_router/go_router.dart';
import 'package:timezone/timezone.dart' as tz;

import '../../platform/platform_info.dart';
import '../../state/settings.dart';
import '../../state/sync_controller.dart';
import '../../util/date_labels.dart';
import '../common/undo_snackbar.dart';
import '../scope.dart';

/// The one-line description of [status] (the web's `syncText`, without the
/// last-synced time). [restored]: `AppSettings.serverRestored`. [message]:
/// `SyncController.message`.
String syncText(
  SyncStatus status, {
  bool restored = false,
  String? message,
}) => switch (status) {
  SyncStatus.local => 'Sync is off on this device',
  SyncStatus.idle => 'Up to date',
  SyncStatus.syncing => 'Syncing…',
  SyncStatus.offline => 'Offline',
  SyncStatus.rejected => "The server refused this device's sync.",
  SyncStatus.historyMismatch => historyMismatchText,
  SyncStatus.error => "Couldn't sync",
  SyncStatus.signedOut when restored =>
    'Your server was restored to before you changed your key. Enter your '
        'password to put your tasks back.',
  SyncStatus.signedOut => 'Signed out. Sign in again to keep syncing.',
  SyncStatus.emailUnconfirmed =>
    'Confirm your email to start syncing. Your tasks are safe on this device.',
  SyncStatus.rotationInProgress =>
    'Sync paused: your encryption key is being replaced.',
  SyncStatus.rotationUnfinished =>
    "Your last key replacement didn't finish. Cancel it to keep syncing.",
  SyncStatus.subscriptionRequired || SyncStatus.subscriptionLapsed =>
    message ?? 'You need a subscription to sync.',
  SyncStatus.disabled => "This account is disabled. Ask the server's operator.",
  SyncStatus.updateRequired => 'Update Velvet to keep syncing',
};

/// A status that needs the person to act, shown as an error that links to
/// Settings.
bool needsAction(SyncStatus status) => switch (status) {
  SyncStatus.rejected ||
  SyncStatus.historyMismatch ||
  SyncStatus.error ||
  SyncStatus.signedOut ||
  SyncStatus.emailUnconfirmed ||
  SyncStatus.rotationUnfinished ||
  SyncStatus.subscriptionRequired ||
  SyncStatus.subscriptionLapsed ||
  SyncStatus.disabled ||
  SyncStatus.updateRequired => true,
  SyncStatus.local ||
  SyncStatus.idle ||
  SyncStatus.syncing ||
  SyncStatus.offline ||
  SyncStatus.rotationInProgress => false,
};

/// Where a new version is.
Uri get releaseUrl => Uri.parse(
  playBuild
      ? 'https://play.google.com/store/apps/details?id=app.velvettasks'
      : 'https://github.com/porplehq/velvet/releases/latest',
);

/// What a tap on a status that [needsAction] opens: Settings, or the new
/// version.
Future<void> _act(BuildContext context, SyncStatus status) async {
  if (status != SyncStatus.updateRequired) {
    await context.push('/settings');
    return;
  }
  final messenger = ScaffoldMessenger.of(context);
  try {
    await VelvetScope.of(context).io.openUrl(releaseUrl);
  } on Object {
    showNote(messenger, "Couldn't open $releaseUrl");
  }
}

/// The sync status as an icon at the top left (the web's top-bar button). Its
/// text is the tooltip and what a screen reader says. A tap syncs, or for a
/// status that [needsAction] opens Settings or the new version. Nothing in
/// local mode.
class SyncIcon extends StatelessWidget {
  const SyncIcon({super.key});

  @override
  Widget build(BuildContext context) {
    final scope = VelvetScope.of(context);
    return ListenableBuilder(
      listenable: Listenable.merge([scope.sync, scope.settings]),
      builder: (context, _) {
        if (scope.settings.mode != DeviceMode.synced) {
          return const SizedBox.shrink();
        }
        final sync = scope.sync;
        final s = Theme.of(context).colorScheme;
        final last = sync.lastSynced;
        final since = last == null
            ? null
            : relativeTime(
                last.millisecondsSinceEpoch,
                scope.clock.now().millisecondsSinceEpoch,
                tz.local,
              );
        final status = sync.status;
        final isError = needsAction(status);
        final text = switch (status) {
          SyncStatus.idle => since == null ? 'Not synced yet' : 'Synced $since',
          SyncStatus.offline =>
            since == null ? 'Offline' : 'Offline · last synced $since',
          _ => syncText(status, message: sync.message),
        };
        final icon = switch (status) {
          SyncStatus.syncing => Icons.sync,
          SyncStatus.idle =>
            since == null ? Icons.cloud_outlined : Icons.cloud_done_outlined,
          _ => isError ? Icons.error_outline : Icons.cloud_off,
        };
        return Semantics(
          // An error is announced by [SyncError].
          liveRegion: !isError && status != SyncStatus.idle,
          child: Tooltip(
            message: text,
            excludeFromSemantics: true,
            child: IconButton(
              onPressed: isError
                  ? () => _act(context, status)
                  : () => sync.syncNow(reason: 'icon'),
              icon: Icon(
                icon,
                semanticLabel: text,
                color: isError ? s.error : s.onSurfaceVariant,
              ),
            ),
          ),
        );
      },
    );
  }
}

/// A status that [needsAction] in words, under the title; it links to
/// Settings or the new version. Nothing otherwise.
class SyncError extends StatefulWidget {
  const SyncError({super.key});

  @override
  State<SyncError> createState() => _SyncErrorState();
}

class _SyncErrorState extends State<SyncError> {
  String? _text;

  @override
  Widget build(BuildContext context) {
    final scope = VelvetScope.of(context);
    return ListenableBuilder(
      listenable: Listenable.merge([scope.sync, scope.settings]),
      builder: (context, _) {
        final sync = scope.sync;
        final status = sync.status;
        if (scope.settings.mode != DeviceMode.synced) {
          _text = null;
        } else if (status != SyncStatus.syncing) {
          // Kept while a sync tries again, so the screen doesn't jump.
          _text = !needsAction(status)
              ? null
              : switch (status) {
                  SyncStatus.error => "Couldn't sync. Check Settings.",
                  SyncStatus.rejected || SyncStatus.historyMismatch =>
                    '${syncText(status)} Check Settings.',
                  // The account statuses: the web's words, verbatim.
                  _ => syncText(status, message: sync.message),
                };
        }
        final text = _text;
        if (text == null) return const SizedBox.shrink();
        return Semantics(
          liveRegion: true,
          child: InkWell(
            onTap: () => _act(context, sync.status),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 24, vertical: 4),
              child: SizedBox(
                width: double.infinity,
                child: Text(
                  text,
                  textAlign: TextAlign.center,
                  style: TextStyle(
                    fontSize: 12,
                    color: Theme.of(context).colorScheme.error,
                  ),
                ),
              ),
            ),
          ),
        );
      },
    );
  }
}
