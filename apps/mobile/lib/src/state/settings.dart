import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:shared_preferences/shared_preferences.dart';

import '../rust/api/types.dart' show NewTaskDto;
import 'add_draft.dart';

enum DeviceMode { welcome, local, synced }

enum ThemeChoice { system, light, dark }

const defaultReminderMinutes = 540;

/// The account this device signs in to: no secret, only who and which key
/// format. Stored as JSON `{email, clientId, keyFormat}` under `account`.
@immutable
class AccountRecord {
  final String email;
  final String clientId;

  /// Always 2, the only key format: a stored record with another (Prio 0.4
  /// and older kept 1 too) reads as no account.
  final int keyFormat;

  const AccountRecord({
    required this.email,
    required this.clientId,
    required this.keyFormat,
  });

  AccountRecord copyWith({String? clientId, int? keyFormat}) => AccountRecord(
    email: email,
    clientId: clientId ?? this.clientId,
    keyFormat: keyFormat ?? this.keyFormat,
  );

  String encode() => jsonEncode({
    'email': email,
    'clientId': clientId,
    'keyFormat': keyFormat,
  });

  /// Null when [raw] isn't an account record.
  static AccountRecord? decode(String raw) {
    try {
      final m = jsonDecode(raw) as Map<String, dynamic>;
      if ((m['keyFormat'] as num).toInt() != 2) return null;
      return AccountRecord(
        email: m['email'] as String,
        clientId: m['clientId'] as String,
        keyFormat: 2,
      );
    } on Object {
      return null;
    }
  }

  @override
  bool operator ==(Object other) =>
      other is AccountRecord &&
      other.email == email &&
      other.clientId == clientId &&
      other.keyFormat == keyFormat;

  @override
  int get hashCode => Object.hash(email, clientId, keyFormat);

  @override
  String toString() => 'AccountRecord($clientId, format $keyFormat)';
}

/// Device-local settings. Setters update memory at once and write behind.
class AppSettings extends ChangeNotifier {
  final SharedPreferences _prefs;

  AppSettings._(this._prefs);

  static Future<AppSettings> load() async =>
      AppSettings._(await SharedPreferences.getInstance());

  Map<String, Object?> _snapshot() => {
    for (final k in _prefs.getKeys()) k: _prefs.get(k),
  };

  /// Re-reads what another isolate (a background run) wrote. Listeners are
  /// told only if a value changed.
  Future<void> reload() async {
    final before = _snapshot();
    await _prefs.reload();
    if (!mapEquals(before, _snapshot())) notifyListeners();
  }

  void _put(String key, Object? value) {
    if (value is String) {
      _prefs.setString(key, value);
    } else if (value is int) {
      _prefs.setInt(key, value);
    } else if (value is bool) {
      _prefs.setBool(key, value);
    } else {
      _prefs.remove(key);
    }
    notifyListeners();
  }

  T _enum<T extends Enum>(List<T> values, String key, T fallback) {
    final s = _prefs.getString(key);
    return values.firstWhere((v) => v.name == s, orElse: () => fallback);
  }

  /// The device mode, as the web's `deviceModeOf`: an [account] means
  /// synced; otherwise a stored `local` means local; otherwise nothing is
  /// chosen yet (welcome). Setting it stores the choice, which only counts
  /// with no account.
  DeviceMode get mode {
    if (account != null) return DeviceMode.synced;
    return _prefs.getString('mode') == DeviceMode.local.name
        ? DeviceMode.local
        : DeviceMode.welcome;
  }

  set mode(DeviceMode v) => _put('mode', v.name);

  /// The account this device signs in to, or null. Its secrets (the session,
  /// the key) are in `SecretStore`, never here.
  AccountRecord? get account {
    final raw = _prefs.getString('account');
    return raw == null ? null : AccountRecord.decode(raw);
  }

  set account(AccountRecord? v) => _put('account', v?.encode());

  String? get lastClientId => _prefs.getString('lastClientId');
  set lastClientId(String? v) => _put('lastClientId', v);

  /// The account id (`uid`) and email this device last signed in to; null
  /// when the server sent no uid (older than 0.6), or before any sign-in.
  /// They tell the cross-account question which account the tasks are from.
  String? get lastUid => _prefs.getString('lastUid');
  set lastUid(String? v) => _put('lastUid', v);

  String? get lastEmail => _prefs.getString('lastEmail');
  set lastEmail(String? v) => _put('lastEmail', v);

  /// The server was restored to before this device's key, until the next
  /// sign-in.
  bool? get serverRestored => _prefs.getBool('serverRestored');
  set serverRestored(bool? v) => _put('serverRestored', v);

  /// The sync server this device's account is on (normalized).
  String? get serverUrl => _prefs.getString('serverUrl');
  set serverUrl(String? v) => _put('serverUrl', v);

  /// When the server was last asked whether it moved (ms since epoch).
  int? get lastMoveCheck => _prefs.getInt('lastMoveCheck');
  set lastMoveCheck(int? v) => _put('lastMoveCheck', v);

  /// The oldest app the server supports, as it last said (the core's).
  String? get minApp => _prefs.getString('minApp');
  set minApp(String? v) => _put('minApp', v);

  /// The host the server moved to, until the notice has been shown once.
  String? get movedNotice => _prefs.getString('movedNotice');
  set movedNotice(String? v) => _put('movedNotice', v);

  /// Minutes after midnight for all-day reminders; null means off.
  int? get reminderMinutes {
    final v = _prefs.getInt('reminderMinutes');
    if (v == null) return defaultReminderMinutes;
    return v < 0 ? null : v;
  }

  set reminderMinutes(int? v) => _put('reminderMinutes', v ?? -1);

  /// The interval last chosen for "Keep reminding", which the next task that
  /// turns it on starts from.
  int get lastNag => _prefs.getInt('lastNag') ?? 15;
  set lastNag(int v) => _put('lastNag', v);

  ThemeChoice get theme =>
      _enum(ThemeChoice.values, 'theme', ThemeChoice.system);
  set theme(ThemeChoice v) => _put('theme', v.name);

  /// Use the device's dynamic (wallpaper) colours instead of Velvet's.
  bool get wallpaperColors => _prefs.getBool('wallpaperColors') ?? false;
  set wallpaperColors(bool v) => _put('wallpaperColors', v);

  /// The home tab to open on (see `tabIdOf`); null means the last opened one.
  String? get startList => _prefs.getString('startList');
  set startList(String? v) => _put('startList', v);

  /// The home tab last opened (see `tabIdOf`). Nothing shows it, so setting
  /// it tells no listener.
  String? get lastList => _prefs.getString('lastList');
  set lastList(String? v) {
    if (v == null) {
      _prefs.remove('lastList');
    } else {
      _prefs.setString('lastList', v);
    }
  }

  /// What the add sheet held when the app was left, until the task is saved or
  /// the sheet closed. Nothing shows it, so setting it tells no listener.
  NewTaskDto? get addDraft {
    final raw = _prefs.getString('addDraft');
    return raw == null ? null : decodeDraft(raw);
  }

  set addDraft(NewTaskDto? v) {
    if (v == null) {
      _prefs.remove('addDraft');
    } else {
      _prefs.setString('addDraft', encodeDraft(v));
    }
  }

  Map<String, int> get shownReminders {
    final raw = _prefs.getString('shownReminders');
    if (raw == null) return {};
    try {
      return (jsonDecode(raw) as Map<String, dynamic>).map(
        (k, v) => MapEntry(k, (v as num).toInt()),
      );
    } on Object {
      return {};
    }
  }

  /// Records [shown]. Another isolate (the app, a background run) may have
  /// recorded reminders since this one loaded, so what is on disk now is
  /// merged in first, keeping the later time per key. [prune] then drops
  /// what is too old to matter.
  Future<void> saveShown(
    Map<String, int> shown, {
    Map<String, int> Function(Map<String, int>)? prune,
  }) async {
    await reload();
    var merged = Map<String, int>.of(shownReminders);
    shown.forEach((k, v) {
      final old = merged[k];
      if (old == null || v > old) merged[k] = v;
    });
    if (prune != null) merged = Map<String, int>.of(prune(merged));
    await _prefs.setString('shownReminders', jsonEncode(merged));
    notifyListeners();
  }

  /// Timers armed with the OS: reminder key to fire time (ms). The OS shows
  /// them without Dart, so at the next replan those past due count as shown.
  Map<String, int> get armedReminders {
    final raw = _prefs.getString('armedReminders');
    if (raw == null) return {};
    try {
      return (jsonDecode(raw) as Map<String, dynamic>).map(
        (k, v) => MapEntry(k, (v as num).toInt()),
      );
    } on Object {
      return {};
    }
  }

  Future<void> saveArmed(Map<String, int> armed) async {
    await _prefs.setString('armedReminders', jsonEncode(armed));
  }

  /// The tasks armed to keep reminding: task id to the start (ms) they count
  /// from. The OS repeats them without Dart.
  Map<String, int> get armedNags {
    final raw = _prefs.getString('armedNags');
    if (raw == null) return {};
    try {
      return (jsonDecode(raw) as Map<String, dynamic>).map(
        (k, v) => MapEntry(k, (v as num).toInt()),
      );
    } on Object {
      return {};
    }
  }

  Future<void> saveArmedNags(Map<String, int> armed) async {
    await _prefs.setString('armedNags', jsonEncode(armed));
  }

  /// When the background sync task last ran (ms since epoch), if ever.
  int? get lastBackgroundRun => _prefs.getInt('lastBackgroundRun');
  set lastBackgroundRun(int? v) => _put('lastBackgroundRun', v);

  /// Actions a background run could not do (the engine did not open in
  /// time), such as `complete:<task id>`; replayed at the next start.
  List<String> get pendingActions =>
      _prefs.getStringList('pendingActions') ?? const [];

  Future<void> addPendingAction(String action) async {
    await reload();
    final now = pendingActions;
    if (now.contains(action)) return;
    await _prefs.setStringList('pendingActions', [...now, action]);
    notifyListeners();
  }

  Future<void> removePendingAction(String action) async {
    await reload();
    final now = pendingActions;
    if (!now.contains(action)) return;
    await _prefs.setStringList('pendingActions', [
      for (final a in now)
        if (a != action) a,
    ]);
    notifyListeners();
  }

  bool get askedExactAlarm => _prefs.getBool('askedExactAlarm') ?? false;
  set askedExactAlarm(bool v) => _put('askedExactAlarm', v);

  /// Instant sync (UnifiedPush) is wanted; on until the person turns it off.
  bool get instantSync => _prefs.getBool('instantSync') ?? true;
  set instantSync(bool v) => _put('instantSync', v);

  /// When (ms since the epoch) this device last registered its push
  /// endpoint with the server; null before any.
  int? get lastPushRegister => _prefs.getInt('lastPushRegister');
  set lastPushRegister(int? v) => _put('lastPushRegister', v);

  bool get askedNotifications => _prefs.getBool('askedNotifications') ?? false;
  set askedNotifications(bool v) => _put('askedNotifications', v);
}
