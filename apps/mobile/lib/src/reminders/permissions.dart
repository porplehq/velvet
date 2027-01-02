import 'package:flutter/material.dart';
import 'package:permission_handler/permission_handler.dart' as ph;

import '../state/settings.dart';

/// What the system says about the two permissions reminders rely on.
class PermissionStates {
  const PermissionStates({
    required this.notifications,
    required this.exactAlarms,
  });

  final bool notifications;
  final bool exactAlarms;
}

/// The system side of [Permissions]; tests replace it.
abstract class PermissionPlatform {
  Future<bool> notifications();

  /// Shows the system prompt. True when allowed afterwards.
  Future<bool> requestNotifications();
  Future<bool> exactAlarms();

  /// Opens the "Alarms & reminders" system screen and returns when the person
  /// comes back. True when allowed afterwards.
  Future<bool> requestExactAlarms();

  /// The app's page in system settings.
  Future<void> openAppSettings();
}

/// permission_handler on Android.
class PlatformPermissions implements PermissionPlatform {
  const PlatformPermissions();

  @override
  Future<bool> notifications() => ph.Permission.notification.isGranted;

  @override
  Future<bool> requestNotifications() async =>
      (await ph.Permission.notification.request()).isGranted;

  @override
  Future<bool> exactAlarms() => ph.Permission.scheduleExactAlarm.isGranted;

  @override
  Future<bool> requestExactAlarms() async =>
      (await ph.Permission.scheduleExactAlarm.request()).isGranted;

  @override
  Future<void> openAppSettings() async {
    await ph.openAppSettings();
  }
}

/// Asks for the notification and exact-alarm permissions, each once on its
/// own (recorded in [AppSettings]), and again only when the person taps Allow
/// in Settings.
class Permissions {
  Permissions(
    this._settings,
    this._platform, {
    BuildContext? Function()? context,
  }) : _context = context ?? (() => null);

  final AppSettings _settings;
  final PermissionPlatform _platform;

  /// A context to show the in-app explanation on; null when there is no
  /// screen to show it on (then nothing is asked and nothing is recorded).
  final BuildContext? Function() _context;

  Future<PermissionStates> states() async => PermissionStates(
    notifications: await _platform.notifications(),
    exactAlarms: await _platform.exactAlarms(),
  );

  /// The system notification prompt (Android 13 and later), once.
  Future<void> ensureNotifications() async {
    if (_settings.askedNotifications) return;
    if (_context() == null) return;
    if (await _platform.notifications()) return;
    _settings.askedNotifications = true;
    await _platform.requestNotifications();
  }

  /// Explains, then opens the exact-alarm system screen, once.
  Future<void> ensureExact() async {
    if (_settings.askedExactAlarm) return;
    final ctx = _context();
    if (ctx == null) return;
    if (await _platform.exactAlarms() || !ctx.mounted) return;
    _settings.askedExactAlarm = true;
    final go = await _explain(
      ctx,
      title: 'Alarms & reminders',
      text:
          'Velvet needs this to remind you at the exact time. Without it, '
          'reminders can arrive a few minutes late.',
      button: 'Open settings',
    );
    if (go) await _platform.requestExactAlarms();
  }

  /// Settings buttons. These always act, whatever was asked before.
  Future<void> grantNotifications() async {
    _settings.askedNotifications = true;
    // Once the system stops showing its prompt, the app's page is the way.
    if (!await _platform.requestNotifications()) {
      await _platform.openAppSettings();
    }
  }

  Future<void> grantExact() async {
    _settings.askedExactAlarm = true;
    await _platform.requestExactAlarms();
  }

  Future<bool> _explain(
    BuildContext context, {
    required String title,
    required String text,
    required String button,
  }) async {
    final go = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(title),
        content: Text(text),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Not now'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(button),
          ),
        ],
      ),
    );
    return go ?? false;
  }
}
