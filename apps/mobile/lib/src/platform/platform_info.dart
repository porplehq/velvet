import 'package:flutter/services.dart';

/// The commit this build is from, passed by CI with
/// `--dart-define=VELVET_COMMIT=<sha>`; `dev` for a local build.
const velvetCommit = String.fromEnvironment('VELVET_COMMIT', defaultValue: 'dev');

/// [velvetCommit] shortened to 7 characters, as git does.
String shortCommit([String commit = velvetCommit]) =>
    commit.length > 7 ? commit.substring(0, 7) : commit;

/// What the platform's side knows about the app and (Android only) other
/// installed apps, over the `app.velvettasks/platform` channel. Tests replace
/// it.
class PlatformInfo {
  const PlatformInfo();

  static const _channel = MethodChannel('app.velvettasks/platform');

  /// The app's version name (`0.7.0`) and build number (pubspec's part after
  /// `+`).
  Future<({String name, int code})> version() async {
    final v = await _channel.invokeMapMethod<String, Object?>('version');
    return (name: v!['name']! as String, code: (v['code']! as num).toInt());
  }

  /// The launcher label of [package], or null when it is not installed.
  Future<String?> appLabel(String package) =>
      _channel.invokeMethod<String>('appLabel', {'package': package});
}
