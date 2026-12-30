import 'package:flutter/services.dart';

/// The most characters a device name has (the server's limit).
const deviceNameMax = 100;

/// The name this device's session gets: `Velvet on <model>`, cut to
/// [deviceNameMax] characters; a null or blank model is "Android".
String deviceName(String? model) {
  final m = model?.trim() ?? '';
  final name = 'Velvet on ${m.isEmpty ? 'Android' : m}';
  final runes = name.runes;
  return runes.length <= deviceNameMax
      ? name
      : String.fromCharCodes(runes.take(deviceNameMax));
}

/// This device's name, from the model MainActivity (or AppDelegate.swift) reports on the
/// `app.velvettasks/tz` channel. A failure (no activity, as in a background run)
/// gives "Velvet on Android".
Future<String> currentDeviceName([
  MethodChannel channel = const MethodChannel('app.velvettasks/tz'),
]) async {
  try {
    return deviceName(await channel.invokeMethod<String>('getDeviceModel'));
  } on Object {
    return deviceName(null);
  }
}
