import 'dart:convert';

import 'package:flutter/foundation.dart' show immutable;
import 'package:flutter_secure_storage/flutter_secure_storage.dart';

import '../rust/api/types.dart';

/// Where the secrets are kept, by name. Injectable so unit tests need no
/// platform channel.
abstract class SecretBackend {
  Future<String?> read(String name);
  Future<void> write(String name, String value);
  Future<void> delete(String name);
}

/// The platform's secure storage (the Android Keystore, the iOS Keychain).
/// On iOS it can be read by a background sync while the phone is locked, and
/// never leaves the phone in a backup.
class SecureSecretBackend implements SecretBackend {
  final FlutterSecureStorage _storage;
  const SecureSecretBackend([
    this._storage = const FlutterSecureStorage(
      iOptions: IOSOptions(
        accessibility: KeychainAccessibility.first_unlock_this_device,
      ),
    ),
  ]);

  @override
  Future<String?> read(String name) => _storage.read(key: name);

  @override
  Future<void> write(String name, String value) =>
      _storage.write(key: name, value: value);

  @override
  Future<void> delete(String name) => _storage.delete(key: name);
}

/// One secret held as a string. Never log or print what it holds.
class Secret {
  final SecretBackend _backend;

  /// The entry's name in secure storage.
  final String name;

  const Secret._(this._backend, this.name);

  Future<String?> read() => _backend.read(name);
  Future<void> write(String value) => _backend.write(name, value);
  Future<void> delete() => _backend.delete(name);
}

/// This device's pending key: kept between a rotation's prepare and its
/// commit, and until it settles (see `session_sync.dart`). Stored as JSON
/// `{client_id, old_client_id, key}`.
class PendingKeySecret {
  final SecretBackend _backend;
  static const name = 'pendingKey';

  const PendingKeySecret._(this._backend);

  /// Null when there is none, or what is stored can't be read as one.
  Future<PendingKeyDto?> read() async {
    final raw = await _backend.read(name);
    if (raw == null) return null;
    try {
      final m = jsonDecode(raw) as Map<String, dynamic>;
      return PendingKeyDto(
        clientId: m['client_id'] as String,
        oldClientId: m['old_client_id'] as String,
        key: m['key'] as String,
      );
    } on Object {
      // Never report what was stored: it holds a key.
      return null;
    }
  }

  Future<void> write(PendingKeyDto p) => _backend.write(
    name,
    jsonEncode({
      'client_id': p.clientId,
      'old_client_id': p.oldClientId,
      'key': p.key,
    }),
  );

  Future<void> delete() => _backend.delete(name);
}

/// This device's push subscription: the endpoint a push distributor gave and
/// the keys the server encrypts to. Stored as JSON `{endpoint, p256dh, auth}`.
@immutable
class PushKeys {
  final String endpoint;

  /// The 65-byte uncompressed P-256 public key, base64url without padding.
  final String p256dh;

  /// The 16-byte auth secret, base64url without padding.
  final String auth;

  const PushKeys({
    required this.endpoint,
    required this.p256dh,
    required this.auth,
  });

  @override
  String toString() => 'PushKeys(<redacted>)';
}

class PushSecret {
  final SecretBackend _backend;
  static const name = 'push';

  const PushSecret._(this._backend);

  /// Null when there is none, or what is stored can't be read as one.
  Future<PushKeys?> read() async {
    final raw = await _backend.read(name);
    if (raw == null) return null;
    try {
      final m = jsonDecode(raw) as Map<String, dynamic>;
      return PushKeys(
        endpoint: m['endpoint'] as String,
        p256dh: m['p256dh'] as String,
        auth: m['auth'] as String,
      );
    } on Object {
      // Never report what was stored: it holds keys.
      return null;
    }
  }

  Future<void> write(PushKeys k) => _backend.write(
    name,
    jsonEncode({'endpoint': k.endpoint, 'p256dh': k.p256dh, 'auth': k.auth}),
  );

  Future<void> delete() => _backend.delete(name);
}

/// The only code that touches the device's secrets: the session token, the
/// encryption key and a pending key. They live only in secure storage, never
/// in `AppSettings`. Never log or print them.
class SecretStore {
  /// The account session's bearer token.
  final Secret session;

  /// The account's encryption key (the 43-character raw form).
  final Secret encryptionKey;
  final PendingKeySecret pendingKey;

  /// The push subscription (endpoint and keys).
  final PushSecret push;

  SecretStore([SecretBackend? backend])
    : this._(backend ?? const SecureSecretBackend());

  SecretStore._(SecretBackend backend)
    : session = Secret._(backend, 'session'),
      encryptionKey = Secret._(backend, 'encryptionKey'),
      pendingKey = PendingKeySecret._(backend),
      push = PushSecret._(backend);

  /// Deletes every secret, the pending key included.
  Future<void> clearAll() async {
    await session.delete();
    await encryptionKey.delete();
    await pendingKey.delete();
    await push.delete();
  }
}
