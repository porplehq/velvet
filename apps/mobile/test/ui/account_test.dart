import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:velvet/src/core/engine.dart';
import 'package:velvet/src/platform/platform_info.dart';
import 'package:velvet/src/rust/api/types.dart';
import 'package:velvet/src/state/settings.dart';
import 'package:velvet/src/state/sync_controller.dart';
import 'package:velvet/src/ui/common/copy_secret.dart';
import 'package:velvet/src/ui/device_io.dart';
import 'package:qr_flutter/qr_flutter.dart';
import 'package:timezone/timezone.dart' as tz;

import '../support/fake_engine.dart';
import '../support/fake_io.dart';
import '../support/pump_app.dart';

/// The engine's default sign-in answers with this client id.
const _clientId = 'fake-client';
const _email = 'me@example.com';
const _account = AccountRecord(
  email: _email,
  clientId: _clientId,
  keyFormat: 2,
);
const _password = 'correct horse battery';

/// 24 words, as the core gives them.
final _words = List.generate(24, (i) => 'word${i + 1}').join(' ');

MeDto _me({
  bool verified = true,
  String clientId = _clientId,
  SubscriptionDto? subscription,
}) => MeDto(
  email: _email,
  emailVerified: verified,
  clientId: clientId,
  keyFormat: 2,
  subscription: subscription,
);

const _subscription = SubscriptionDto(
  text: 'Renews February 11.',
  button: 'Manage subscription',
  page: 'https://velvet.example/#/billing',
  deleteWarning: 'This also cancels your subscription now.',
);

SessionInfoDto _session(
  int id,
  String name, {
  bool current = false,
  String kind = 'device',
  List<String> scopes = const ['sync'],
  int? expiresMs,
}) => SessionInfoDto(
  id: id,
  kind: kind,
  name: name,
  scopes: scopes,
  // Made a week before the test's now, used an hour before it.
  createdMs: testNow.subtract(const Duration(days: 7)).millisecondsSinceEpoch,
  lastUsedMs: testNow.subtract(const Duration(hours: 1)).millisecondsSinceEpoch,
  expiresMs: expiresMs,
  current: current,
);

final _sessions = [
  _session(1, 'Velvet on test', current: true),
  _session(2, 'Pixel 8'),
  _session(
    3,
    'agent',
    kind: 'token',
    scopes: ['sync', 'account:read'],
    expiresMs: DateTime.utc(2027, 1, 31).millisecondsSinceEpoch,
  ),
];

FakeEngineApi _engine({MeDto? me}) {
  final mine = summary('My Tasks');
  return FakeEngineApi()
    ..listsResult = [mine]
    ..views[mine.key] = view(mine)
    ..meResult = me ?? _me()
    ..sessionsResult = _sessions;
}

/// A tall phone, so the whole Account screen is built at once.
void _tall(WidgetTester tester) {
  tester.view.physicalSize = const Size(412 * 3, 3000 * 3);
  tester.view.devicePixelRatio = 3;
  addTearDown(tester.view.reset);
}

Future<TestApp> _signedIn(
  WidgetTester tester,
  FakeEngineApi engine, {
  bool signedIn = true,
  SyncStatus? status,
  DeviceIo io = const PlatformIo(),
}) {
  _tall(tester);
  return pumpVelvet(
    tester,
    engine,
    account: _account,
    signedIn: signedIn,
    lastClientId: _clientId,
    status: status,
    io: io,
  );
}

Future<void> _tap(WidgetTester tester, Finder f) async {
  await tester.ensureVisible(f);
  await tester.pumpAndSettle();
  await tester.tap(f);
  await tester.pumpAndSettle();
}

Future<void> _tapText(WidgetTester tester, String text) =>
    _tap(tester, find.text(text).last);

Future<void> _openSettings(WidgetTester tester) =>
    _tap(tester, find.byIcon(Icons.settings_outlined));

Future<void> _openAccount(WidgetTester tester) async {
  await _openSettings(tester);
  await _tapText(tester, 'Account and devices');
}

final _passwordField = find.byKey(const ValueKey('password-field'));

/// Types the password into the open prompt and confirms with [label].
Future<void> _confirmPassword(
  WidgetTester tester,
  String label, {
  String password = _password,
}) async {
  await tester.enterText(_passwordField, password);
  await tester.pumpAndSettle();
  await _tap(
    tester,
    find.descendant(
      of: find.byType(Dialog),
      matching: find.widgetWithText(FilledButton, label),
    ),
  );
}

bool _enabled(WidgetTester tester, Finder f) =>
    tester.widget<ButtonStyleButton>(f).onPressed != null;

/// Records what reaches the `app.velvettasks/tz` channel's `copySensitive` and the
/// plain clipboard.
class _Clipboards {
  final List<String> sensitive = [];
  final List<String> plain = [];

  _Clipboards(WidgetTester tester) {
    final m = tester.binding.defaultBinaryMessenger;
    m.setMockMethodCallHandler(const MethodChannel('app.velvettasks/tz'), (
      c,
    ) async {
      if (c.method == 'copySensitive') {
        sensitive.add((c.arguments as Map)['text'] as String);
      }
      return null;
    });
    m.setMockMethodCallHandler(SystemChannels.platform, (c) async {
      if (c.method == 'Clipboard.setData') {
        plain.add((c.arguments as Map)['text'] as String);
      }
      return null;
    });
    addTearDown(() {
      m.setMockMethodCallHandler(
        const MethodChannel('app.velvettasks/tz'),
        null,
      );
      m.setMockMethodCallHandler(SystemChannels.platform, null);
    });
  }
}

void main() {
  testWidgets('settings shows who is signed in', (tester) async {
    await _signedIn(tester, _engine());
    await _openSettings(tester);
    expect(find.text('Up to date'), findsOneWidget);
    expect(find.text('Sync now'), findsOneWidget);
    expect(find.text('Account and devices'), findsOneWidget);
    expect(
      find.text('Signed in as $_email on tasks.example.com'),
      findsOneWidget,
    );
    // Changing server is signing out and in elsewhere; the key is in
    // Account and devices. The one "Server" is About's version line.
    expect(find.text('Server'), findsOneWidget);
    expect(find.text('Change'), findsNothing);
    expect(find.text('Show key'), findsNothing);
    expect(find.text('Turn off sync on this device'), findsNothing);
    expect(find.text('Sign in'), findsNothing);
  });

  testWidgets('signed out offers sign in without a key step', (tester) async {
    final engine = _engine();
    final app = await _signedIn(
      tester,
      engine,
      signedIn: false,
      status: SyncStatus.signedOut,
    );
    await _openSettings(tester);
    expect(
      find.text('Signed out. Sign in again to keep syncing.'),
      findsOneWidget,
    );
    expect(find.text('Use on this device only'), findsOneWidget);
    expect(find.text("Remove this device's data"), findsOneWidget);
    expect(find.text('Account and devices'), findsNothing);

    await _tapText(tester, 'Sign in');
    final server = tester.widget<TextField>(
      find.byKey(const ValueKey('signin-server')),
    );
    expect(server.controller!.text, testServer);
    expect(server.readOnly, isTrue);
    expect(
      tester
          .widget<TextField>(find.byKey(const ValueKey('signin-email')))
          .controller!
          .text,
      _email,
    );
    await tester.enterText(
      find.byKey(const ValueKey('signin-password')),
      _password,
    );
    await tester.pumpAndSettle();
    await _tap(tester, find.byKey(const ValueKey('signin-submit')));

    expect(engine.callsTo('login').single.args['email'], _email);
    expect(find.textContaining('Enter your encryption key'), findsNothing);
    expect(await app.secrets.session.read(), 'fake-token');
    expect(await app.secrets.encryptionKey.read(), testKey);
    // Back in Settings, signed in.
    expect(
      find.text('Signed in as $_email on tasks.example.com'),
      findsOneWidget,
    );
  });

  testWidgets('change password ticks every other session', (tester) async {
    final engine = _engine();
    await _signedIn(tester, engine);
    await _openAccount(tester);
    await _tapText(tester, 'Change password');

    final change = find.widgetWithText(FilledButton, 'Change');
    expect(_enabled(tester, change), isFalse);
    // Every other session is listed, ticked; this one isn't.
    expect(find.textContaining('Velvet on test'), findsNothing);
    for (final name in [
      'Pixel 8, last used 1 hr ago',
      'agent (token), last used 1 hr ago',
    ]) {
      final box = tester.widget<CheckboxListTile>(
        find.widgetWithText(CheckboxListTile, name),
      );
      expect(box.value, isTrue, reason: name);
    }
    await tester.enterText(
      find.byKey(const ValueKey('current-password')),
      'old password',
    );
    await tester.enterText(
      find.byKey(const ValueKey('new-password')),
      _password,
    );
    await tester.enterText(
      find.byKey(const ValueKey('repeat-password')),
      _password,
    );
    await tester.pumpAndSettle();
    await _tap(tester, change);

    final call = engine.callsTo('changePassword').single;
    expect(call.args['current'], 'old password');
    expect(call.args['next'], _password);
    expect(call.args['revoke'], [2, 3]);
    expect(
      find.text(
        'Password changed. 2 other devices and tokens were signed out.',
      ),
      findsOneWidget,
    );
    expect(find.text('Account and devices'), findsOneWidget); // its title
  });

  testWidgets('sign out keeps the tasks', (tester) async {
    final engine = _engine();
    final app = await _signedIn(tester, engine);
    await _openAccount(tester);
    await _tapText(tester, 'Sign out');
    expect(find.text('Sign out of this device?'), findsOneWidget);
    expect(
      find.text(
        'Your tasks and key stay here, so signing back in needs only your '
        'password.',
      ),
      findsOneWidget,
    );
    await _tap(tester, find.widgetWithText(FilledButton, 'Sign out'));

    expect(engine.callsTo('logout'), hasLength(1));
    expect(engine.callsTo('clear'), isEmpty);
    expect(await app.secrets.session.read(), isNull);
    expect(await app.secrets.encryptionKey.read(), testKey);
    expect(app.settings.mode, DeviceMode.synced);
    // Back in Settings, signed out.
    expect(find.text('Sign in'), findsOneWidget);
    expect(find.text('Account and devices'), findsNothing);
  });

  testWidgets('sign out and remove data shows welcome', (tester) async {
    final io = FakeDeviceIo();
    final engine = _engine()
      ..execResult = const CommandOutputDto.export_('{"lists":[]}');
    final app = await _signedIn(tester, engine, io: io);
    await _openAccount(tester);
    await _tapText(tester, "Sign out and remove this device's data");
    expect(find.text("Remove this device's tasks and key?"), findsOneWidget);
    expect(
      find.text(
        "Tasks that haven't synced are lost. Export them first if you need "
        'them.',
      ),
      findsOneWidget,
    );
    // Export first: the existing export.
    await _tap(
      tester,
      find.descendant(of: find.byType(Dialog), matching: find.text('Export')),
    );
    expect(io.shared.single.name, 'velvet-export-2026-12-04.json');
    expect(find.text("Remove this device's tasks and key?"), findsOneWidget);

    await _tap(
      tester,
      find.widgetWithText(FilledButton, 'Sign out and remove data'),
    );
    expect(engine.callsTo('clear'), hasLength(1));
    expect(app.settings.mode, DeviceMode.welcome);
    expect(app.settings.account, isNull);
    expect(await app.secrets.encryptionKey.read(), isNull);
    expect(find.text('Welcome to Velvet'), findsOneWidget);
  });

  testWidgets('delete account needs the password and leaves the device local', (
    tester,
  ) async {
    final engine = _engine();
    final app = await _signedIn(tester, engine);
    await _openAccount(tester);
    await _tapText(tester, 'Delete account');
    expect(find.text('Delete account?'), findsOneWidget);
    expect(
      find.text(
        "The server's copy of every task is deleted. This device keeps its "
        'tasks, on this device only. Export them first if you want a copy.',
      ),
      findsOneWidget,
    );
    final confirm = find.descendant(
      of: find.byType(Dialog),
      matching: find.widgetWithText(FilledButton, 'Delete account'),
    );
    expect(_enabled(tester, confirm), isFalse);
    await _confirmPassword(tester, 'Delete account');

    expect(engine.callsTo('deleteAccount').single.args['password'], _password);
    expect(app.settings.mode, DeviceMode.local);
    expect(app.settings.account, isNull);
    expect(engine.callsTo('clear'), isEmpty); // the tasks stay
    expect(find.text('Turn on sync'), findsOneWidget);
  });

  testWidgets('the subscription opens its web page, and is asked for again '
      'on return', (tester) async {
    final engine = _engine(me: _me(subscription: _subscription));
    final io = FakeDeviceIo();
    await _signedIn(tester, engine, io: io);
    await _openAccount(tester);
    expect(find.text('Subscription'), findsOneWidget);
    expect(find.text('Renews February 11.'), findsOneWidget);
    await _tapText(tester, 'Manage subscription');
    expect(io.opened, [Uri.parse('https://velvet.example/#/billing')]);

    engine.meResult = _me(
      subscription: const SubscriptionDto(text: 'Free account.'),
    );
    for (final state in [
      AppLifecycleState.inactive,
      AppLifecycleState.hidden,
      AppLifecycleState.paused,
      AppLifecycleState.hidden,
      AppLifecycleState.inactive,
      AppLifecycleState.resumed,
    ]) {
      tester.binding.handleAppLifecycleStateChanged(state);
    }
    await tester.pumpAndSettle();
    expect(find.text('Free account.'), findsOneWidget);
    expect(find.text('Manage subscription'), findsNothing);
  });

  testWidgets('deleting the account says what happens to the subscription', (
    tester,
  ) async {
    final engine = _engine(me: _me(subscription: _subscription));
    await _signedIn(tester, engine);
    await _openAccount(tester);
    await _tapText(tester, 'Delete account');
    expect(
      find.textContaining('This also cancels your subscription now.'),
      findsOneWidget,
    );
  });

  testWidgets('delete asks for the subscription again, and stops without an '
      'answer', (tester) async {
    final engine = _engine();
    await _signedIn(tester, engine);
    await _openAccount(tester);
    engine.fail('me', const VelvetException('sync_unreachable', 'offline'));
    await _tapText(tester, 'Delete account');
    expect(find.text('Delete account?'), findsNothing);
    // Subscribed since the screen opened.
    engine.meResult = _me(subscription: _subscription);
    await _tapText(tester, 'Delete account');
    expect(
      find.textContaining('This also cancels your subscription now.'),
      findsOneWidget,
    );
    expect(engine.callsTo('deleteAccount'), isEmpty);
  });

  testWidgets('a server without subscriptions shows none', (tester) async {
    await _signedIn(tester, _engine());
    await _openAccount(tester);
    expect(find.text('Subscription'), findsNothing);
  });

  testWidgets('a sync paused for the subscription offers its page', (
    tester,
  ) async {
    final engine = _engine(
      me: _me(
        subscription: const SubscriptionDto(
          text: 'Paused.',
          button: 'Renew',
          page: 'https://velvet.example/#/billing',
        ),
      ),
    );
    final io = FakeDeviceIo();
    await _signedIn(
      tester,
      engine,
      status: SyncStatus.subscriptionLapsed,
      io: io,
    );
    await _openSettings(tester);
    await _tapText(tester, 'Renew');
    expect(io.opened, hasLength(1));
  });

  testWidgets("Google Play's version shows the subscription without a button", (
    tester,
  ) async {
    playBuild = true;
    addTearDown(() => playBuild = false);
    await _signedIn(tester, _engine(me: _me(subscription: _subscription)));
    await _openAccount(tester);
    expect(find.text('Subscription'), findsOneWidget);
    expect(find.text(_subscription.text), findsOneWidget);
    expect(find.text('Manage subscription'), findsNothing);
  });

  testWidgets("Google Play's version offers no page for a paused sync", (
    tester,
  ) async {
    playBuild = true;
    addTearDown(() => playBuild = false);
    final engine = _engine(
      me: _me(
        subscription: const SubscriptionDto(
          text: 'Paused.',
          button: 'Renew',
          page: 'https://velvet.example/#/billing',
        ),
      ),
    );
    await _signedIn(tester, engine, status: SyncStatus.subscriptionLapsed);
    await _openSettings(tester);
    expect(engine.callsTo('me'), isNotEmpty);
    expect(find.text('Renew'), findsNothing);
  });

  testWidgets('wrong password in the prompt says so', (tester) async {
    final engine = _engine()
      ..fail(
        'deleteAccount',
        const VelvetException(
          'account',
          'account: wrong password',
          code: 'wrong_password',
        ),
      );
    final app = await _signedIn(tester, engine);
    await _openAccount(tester);
    await _tapText(tester, 'Delete account');
    await _confirmPassword(tester, 'Delete account', password: 'wrong');
    expect(find.text("That password isn't right."), findsOneWidget);
    expect(find.text('Delete account?'), findsOneWidget); // still open
    expect(app.settings.mode, DeviceMode.synced);
  });

  testWidgets('devices list marks this device and revokes another', (
    tester,
  ) async {
    final engine = _engine();
    await _signedIn(tester, engine);
    await _openAccount(tester);
    expect(find.text('Velvet on test · This device'), findsOneWidget);
    expect(
      find.text('Device · Last used 1 hr ago · Created Nov 27, 2026'),
      findsNWidgets(2),
    );
    expect(
      find.text('Token · Last used 1 hr ago · Created Nov 27, 2026'),
      findsOneWidget,
    );
    expect(
      find.text('sync, account:read · Expires Jan 31, 2027, 12:00 AM'),
      findsOneWidget,
    );
    // Revoke on the others only.
    expect(find.text('Revoke'), findsNWidgets(2));
    final reads = engine.callsTo('sessions').length;

    await _tap(
      tester,
      find.descendant(
        of: find.ancestor(
          of: find.text('Pixel 8'),
          matching: find.byType(ListTile),
        ),
        matching: find.text('Revoke'),
      ),
    );
    expect(find.text('Sign Pixel 8 out?'), findsOneWidget);
    expect(
      find.text(
        'It stops syncing until it signs in again. Its tasks stay on it.',
      ),
      findsOneWidget,
    );
    await _tap(tester, find.widgetWithText(FilledButton, 'Sign out'));
    expect(engine.callsTo('revokeSession').single.args['id'], 2);
    expect(engine.callsTo('sessions').length, reads + 1);
  });

  testWidgets('setup code shows a QR, a code and a countdown that expires', (
    tester,
  ) async {
    final engine = _engine();
    final app = await _signedIn(tester, engine);
    await _openAccount(tester);
    await _tapText(tester, 'Show a setup code');

    const code = fakeSetupCode;
    expect(
      find.text('Scan this code on your new device, or paste it there.'),
      findsOneWidget,
    );
    final qr = tester.widget<QrImageView>(find.byType(QrImageView));
    expect(qr.size, 220);
    expect(qr.errorCorrectionLevel, QrErrorCorrectLevel.M);
    expect(find.text(code), findsOneWidget);
    expect(find.text('Expires in 10 minutes'), findsOneWidget);

    // The countdown, on the app's clock from when the code arrived.
    Future<void> at(Duration d) async {
      app.clock.set(testNow.add(d));
      await tester.pump(const Duration(seconds: 1));
    }

    await at(const Duration(minutes: 4, seconds: 30));
    expect(find.text('Expires in 6 minutes'), findsOneWidget);
    await at(const Duration(minutes: 9, seconds: 30));
    expect(find.text('Expires in 1 minute'), findsOneWidget);
    await at(const Duration(minutes: 10));
    await tester.pumpAndSettle();
    expect(find.text('This code has expired.'), findsOneWidget);
    expect(find.byType(QrImageView), findsNothing);
    expect(find.text(code), findsNothing);

    // Shown again, then left: it is gone when the screen opens again.
    await _tapText(tester, 'Show a setup code');
    expect(find.text(code), findsOneWidget);
    expect(find.text('This code has expired.'), findsNothing);
    await tester.pageBack();
    await tester.pumpAndSettle();
    await _tapText(tester, 'Account and devices');
    expect(find.text(code), findsNothing);
    expect(find.byType(QrImageView), findsNothing);
  });

  testWidgets('a new device is linked by choosing its number', (tester) async {
    final engine = _engine();
    await _signedIn(tester, engine);
    await _openAccount(tester);
    final asks = LinkStateDto.asks(
      deviceName: 'Chrome, Windows',
      numbers: Uint8List.fromList([27, 64, 81]),
    );
    Future<void> ask() async {
      await _tapText(tester, 'Show a setup code');
      engine.answer('linkPoll', asks);
      await tester.pump(const Duration(seconds: 2));
      await tester.pumpAndSettle();
      expect(find.byType(QrImageView), findsNothing);
      expect(find.text('Link this device?'), findsOneWidget);
      expect(
        find.text(
          'Chrome, Windows wants to join your account. It will be able to see '
          'and change all your tasks.',
        ),
        findsOneWidget,
      );
    }

    await ask();
    await _tapText(tester, '64');
    expect(engine.callsTo('linkChoose').single.args['number'], 64);
    expect(find.text('Linking…'), findsOneWidget);
    final reads = engine.callsTo('sessions').length;
    engine.answer('linkPoll', const LinkStateDto.linked());
    await tester.pump(const Duration(seconds: 2));
    await tester.pumpAndSettle();
    expect(find.text('Device linked.'), findsOneWidget);
    expect(engine.callsTo('sessions').length, reads + 1);
    expect(engine.callsTo('linkDeny'), isEmpty);

    await ask();
    engine.fail(
      'linkChoose',
      const VelvetException(
        'account',
        "That's not the number.",
        code: 'wrong_number',
      ),
    );
    await _tapText(tester, '27');
    expect(find.text("That's not the number."), findsOneWidget);
    expect(find.text('Show a setup code'), findsOneWidget);

    await ask();
    await _tapText(tester, "Don't link");
    expect(engine.callsTo('linkDeny'), hasLength(1));
    expect(find.text('Show a setup code'), findsOneWidget);
  });

  testWidgets('a token is shown once with its settings', (tester) async {
    final clip = _Clipboards(tester);
    final engine = _engine();
    await _signedIn(tester, engine);
    await _openAccount(tester);
    final reads = engine.callsTo('sessions').length;
    await _tapText(tester, 'Create token');

    final create = find.widgetWithText(FilledButton, 'Create');
    expect(_enabled(tester, create), isFalse);
    await tester.enterText(find.byKey(const ValueKey('token-name')), ' agent ');
    await tester.pumpAndSettle();
    // sync is always on.
    final sync = tester.widget<CheckboxListTile>(
      find.widgetWithText(CheckboxListTile, 'sync'),
    );
    expect(sync.value, isTrue);
    expect(sync.onChanged, isNull);
    await _tap(tester, find.widgetWithText(CheckboxListTile, 'account:read'));
    // An expiry date from the date picker: through that day, in this zone.
    await _tap(tester, find.widgetWithText(RadioListTile<String>, 'A date'));
    expect(find.byType(DatePickerDialog), findsOneWidget);
    await _tapText(tester, '15');
    await _tapText(tester, 'OK');
    expect(find.text('Through Dec 15, 2026'), findsOneWidget);
    await _tap(tester, create);

    final call = engine.callsTo('createToken').single;
    expect(call.args['name'], 'agent');
    expect(call.args['scopes'], ['sync', 'account:read']);
    expect(
      call.args['expiry'],
      TokenExpiryDto.through(date: '2026-12-15', tz: tz.local.name),
    );
    expect(
      find.text(
        'Token agent created. Give it to the agent with these settings.',
      ),
      findsOneWidget,
    );
    expect(find.text('fake-agent-token'), findsOneWidget);
    const env =
        'VELVET_SERVER=$testServer\n'
        'VELVET_TOKEN=fake-agent-token\n'
        'VELVET_CLIENT_ID=$_clientId\n'
        'VELVET_KEY_FORMAT=2';
    expect(find.text(env), findsOneWidget);
    expect(
      find.text('The agent also needs your encryption key as VELVET_KEY.'),
      findsOneWidget,
    );
    // The token is a secret on the clipboard.
    await _tap(tester, find.byKey(const ValueKey('copy-token')));
    expect(clip.sensitive, ['fake-agent-token']);
    expect(clip.plain, isEmpty);

    await _tapText(tester, 'Done');
    expect(find.text('fake-agent-token'), findsNothing);
    expect(find.text('Show a setup code'), findsOneWidget); // Account again
    expect(engine.callsTo('sessions').length, reads + 1);
  });

  testWidgets('show key needs the password and hides on leaving', (
    tester,
  ) async {
    final clip = _Clipboards(tester);
    final engine = _engine()..answer('keyWords', _words);
    await _signedIn(tester, engine);
    await _openAccount(tester);
    expect(find.text('word1'), findsNothing);
    await _tapText(tester, 'Show encryption key');
    await _confirmPassword(tester, 'Show');

    expect(engine.callsTo('checkPassword').single.args['password'], _password);
    expect(find.text('Your encryption key, as 24 words:'), findsOneWidget);
    expect(find.text('word24'), findsOneWidget);
    expect(find.text(testKey), findsOneWidget);
    expect(
      find.text(
        'Save these in your password manager. Without them, nobody can '
        'recover your tasks.',
      ),
      findsOneWidget,
    );
    await _tap(tester, find.byKey(const ValueKey('copy-words')));
    await _tap(tester, find.byKey(const ValueKey('copy-raw-key')));
    expect(clip.sensitive, [_words, testKey]);
    expect(clip.plain, isEmpty);

    await tester.pageBack();
    await tester.pumpAndSettle();
    await _tapText(tester, 'Account and devices');
    expect(find.text('word1'), findsNothing);
    expect(find.text(testKey), findsNothing);
    expect(find.text('Show encryption key'), findsOneWidget);
  });

  testWidgets('replace key shows the new words and the applied count', (
    tester,
  ) async {
    final engine = _engine()
      ..answer('keyWords', _words)
      ..answer(
        'rejoin',
        const RejoinDto(changed: true, applied: 3, leftOut: 0),
      );
    await _signedIn(tester, engine);
    await _openAccount(tester);
    await _tapText(tester, 'Replace encryption key');
    expect(find.text('Replace encryption key?'), findsOneWidget);
    expect(
      find.text(
        'Replacing the encryption key protects future data only: anyone who '
        'synced with the old key keeps what they have. Your other devices '
        'are signed out, and each needs the new key to sign in again.',
      ),
      findsOneWidget,
    );
    await _confirmPassword(tester, 'Replace key');

    expect(engine.callsTo('rotateCommit'), hasLength(1));
    expect(find.text('Your new encryption key, as 24 words:'), findsOneWidget);
    expect(find.text('word24'), findsOneWidget);
    expect(
      find.text('3 changes from this device were added after the key change.'),
      findsOneWidget,
    );
    final done = find.widgetWithText(FilledButton, 'Done');
    expect(_enabled(tester, done), isFalse);
    await _tapText(tester, "I've saved them");
    await _tap(tester, done);
    expect(find.text('word24'), findsNothing);
    expect(find.text('Replace encryption key'), findsOneWidget);
  });

  testWidgets('set up Taskwarrior shows the settings after the password', (
    tester,
  ) async {
    final clip = _Clipboards(tester);
    final engine = _engine();
    await _signedIn(tester, engine);
    await _openAccount(tester);
    expect(
      find.text(
        'Use Taskwarrior 3 with this account. Needs Taskwarrior 3.6 or later. '
        'Setting it up adds a device named Taskwarrior, which you can sign out '
        'from the devices list.',
      ),
      findsOneWidget,
    );
    final reads = engine.callsTo('sessions').length;
    await _tapText(tester, 'Set up Taskwarrior');
    await _confirmPassword(tester, 'Set up');

    expect(engine.callsTo('checkPassword').single.args['password'], _password);
    final made = engine.callsTo('createToken').single;
    expect(made.args['name'], 'Taskwarrior');
    expect(made.args['scopes'], isEmpty);
    expect(made.args['expiry'], const TokenExpiryDto.never());
    expect(
      find.text('Add these lines to your taskrc, then run task sync:'),
      findsOneWidget,
    );
    for (final name in [
      'sync.server.url',
      'sync.server.client_id',
      'sync.encryption_secret',
    ]) {
      expect(find.text(name), findsOneWidget, reason: name);
    }
    const url = '$testServer/s/fake-agent-token/';
    expect(find.text(url), findsOneWidget);
    expect(find.text(_clientId), findsOneWidget);
    expect(find.text(testKey), findsOneWidget);
    expect(find.text('Set up Taskwarrior'), findsNothing);
    // The devices list is read again (the new token is in it).
    expect(engine.callsTo('sessions').length, reads + 1);

    // Each setting holds the token or the key: the sensitive clipboard.
    for (final name in [
      'sync.server.url',
      'sync.server.client_id',
      'sync.encryption_secret',
    ]) {
      await _tap(tester, find.byKey(ValueKey('copy-$name')));
    }
    expect(clip.sensitive, [url, _clientId, testKey]);
    expect(clip.plain, isEmpty);

    await _tapText(tester, 'Hide');
    expect(find.text('sync.server.url'), findsNothing);
    expect(find.text(url), findsNothing);
    expect(find.text(testKey), findsNothing);
    expect(find.text('Set up Taskwarrior'), findsOneWidget);
  });

  testWidgets('the Taskwarrior settings go when Account closes', (
    tester,
  ) async {
    final engine = _engine();
    await _signedIn(tester, engine);
    await _openAccount(tester);
    await _tapText(tester, 'Set up Taskwarrior');
    await _confirmPassword(tester, 'Set up');
    expect(find.text(testKey), findsOneWidget);

    await tester.pageBack();
    await tester.pumpAndSettle();
    await _tapText(tester, 'Account and devices');
    expect(find.text(testKey), findsNothing);
    expect(find.text('sync.server.url'), findsNothing);
    expect(find.text('Set up Taskwarrior'), findsOneWidget);
  });

  testWidgets('key replacement notice mentions Taskwarrior', (tester) async {
    final engine = _engine()
      ..sessionsResult = [
        ..._sessions,
        _session(4, 'Taskwarrior', kind: 'token', scopes: const []),
      ]
      ..answer('keyWords', _words);
    await _signedIn(tester, engine);
    await _openAccount(tester);
    await _tapText(tester, 'Replace encryption key');
    await _confirmPassword(tester, 'Replace key');

    expect(find.text('Your new encryption key, as 24 words:'), findsOneWidget);
    expect(
      find.text(
        'Taskwarrior was signed out. To set it up again, run "velvet '
        'taskwarrior", then "velvet taskwarrior --repair".',
      ),
      findsOneWidget,
    );
  });

  testWidgets('the new words stay when the revoked token rows drop out', (
    tester,
  ) async {
    final engine = _engine()
      ..sessionsResult = [
        ..._sessions,
        _session(4, 'Taskwarrior', kind: 'token', scopes: const []),
      ]
      ..sessionsAfterRotate = _sessions
      ..answer('keyWords', _words);
    await _signedIn(tester, engine);
    await _openAccount(tester);
    await _tapText(tester, 'Replace encryption key');
    await _confirmPassword(tester, 'Replace key');

    expect(find.text('Your new encryption key, as 24 words:'), findsOneWidget);
    expect(find.text('word24'), findsOneWidget);
    expect(find.textContaining('Taskwarrior was signed out'), findsOneWidget);
  });

  testWidgets('the new words show when the keyboard hid the key section', (
    tester,
  ) async {
    final engine = _engine()
      ..sessionsResult = [
        ..._sessions,
        _session(4, 'Taskwarrior', kind: 'token', scopes: const []),
      ]
      ..sessionsAfterRotate = _sessions
      ..answer('keyWords', _words);
    await _signedIn(tester, engine);
    await _openAccount(tester);
    // A phone whose screen ends just under the button, as when the section
    // is reached by scrolling down.
    final replace = find.text('Replace encryption key');
    final bottom = tester.getBottomLeft(replace).dy;
    tester.view.physicalSize = Size(412 * 3, (bottom + 24) * 3);
    await tester.pumpAndSettle();
    await tester.tap(replace);
    await tester.pumpAndSettle();
    // The keyboard opens for the password: the screen's list gets shorter.
    tester.view.viewInsets = const FakeViewPadding(bottom: 400 * 3);
    addTearDown(tester.view.resetViewInsets);
    await tester.pumpAndSettle();
    await tester.enterText(_passwordField, _password);
    await tester.pumpAndSettle();
    await tester.tap(
      find.descendant(
        of: find.byType(Dialog),
        matching: find.widgetWithText(FilledButton, 'Replace key'),
      ),
    );
    await tester.pumpAndSettle();
    tester.view.resetViewInsets();
    await tester.pumpAndSettle();

    expect(find.text('Your new encryption key, as 24 words:'), findsOneWidget);
    expect(find.textContaining('Taskwarrior was signed out'), findsOneWidget);
    // The revoked token's row is gone (the devices list was read again).
    expect(find.text('Revoke'), findsNWidgets(2));
  });

  testWidgets('a key replacement without Taskwarrior says nothing of it', (
    tester,
  ) async {
    final engine = _engine()..answer('keyWords', _words);
    await _signedIn(tester, engine);
    await _openAccount(tester);
    await _tapText(tester, 'Replace encryption key');
    await _confirmPassword(tester, 'Replace key');

    expect(find.text('Your new encryption key, as 24 words:'), findsOneWidget);
    expect(find.textContaining('Taskwarrior was signed out'), findsNothing);
  });

  testWidgets('a password change that signs Taskwarrior out says so', (
    tester,
  ) async {
    final engine = _engine()
      ..sessionsResult = [
        ..._sessions,
        _session(4, 'Taskwarrior', kind: 'token', scopes: const []),
      ];
    await _signedIn(tester, engine);
    await _openAccount(tester);
    const notice = 'Taskwarrior was signed out. Set it up again here.';
    expect(find.text(notice), findsNothing);
    await _tapText(tester, 'Change password');
    await tester.enterText(
      find.byKey(const ValueKey('current-password')),
      'old password',
    );
    await tester.enterText(
      find.byKey(const ValueKey('new-password')),
      _password,
    );
    await tester.enterText(
      find.byKey(const ValueKey('repeat-password')),
      _password,
    );
    await tester.pumpAndSettle();
    await _tap(tester, find.widgetWithText(FilledButton, 'Change'));

    expect(engine.callsTo('changePassword').single.args['revoke'], [2, 3, 4]);
    expect(find.text(notice), findsOneWidget);
    // Setting it up again drops the notice.
    await _tapText(tester, 'Set up Taskwarrior');
    await _confirmPassword(tester, 'Set up');
    await _tapText(tester, 'Hide');
    expect(find.text(notice), findsNothing);
  });

  testWidgets('cancel the key replacement from the status', (tester) async {
    final engine = _engine();
    final app = await _signedIn(
      tester,
      engine,
      status: SyncStatus.rotationUnfinished,
    );
    // This device's pending key: the replacement had gone through.
    await app.secrets.pendingKey.write(
      PendingKeyDto(
        clientId: 'new-client',
        oldClientId: _clientId,
        key: 'n' * 43,
      ),
    );
    engine
      ..answer('me', _me(clientId: 'new-client'))
      ..answer(
        'rejoin',
        const RejoinDto(changed: true, applied: 2, leftOut: 0),
      );
    await _openSettings(tester);
    expect(
      find.text(
        "Your last key replacement didn't finish. Cancel it to keep syncing.",
      ),
      findsOneWidget,
    );
    await _tapText(tester, 'Cancel the key replacement');
    expect(find.text('Cancel the key replacement?'), findsOneWidget);
    expect(
      find.text('The account keeps its current key, and sync goes on with it.'),
      findsOneWidget,
    );
    await _confirmPassword(tester, 'Cancel the replacement');

    expect(engine.callsTo('rotateAbort').single.args['password'], _password);
    expect(
      find.text(
        'Your key replacement went through: this device now uses the new '
        'key. 2 changes from this device were added after the key change.',
      ),
      findsOneWidget,
    );
    expect(await app.secrets.encryptionKey.read(), 'n' * 43);
  });

  testWidgets('the key replacement can be cancelled in Account too', (
    tester,
  ) async {
    await _signedIn(tester, _engine(), status: SyncStatus.rotationInProgress);
    await _openAccount(tester);
    expect(find.text('Cancel the key replacement'), findsOneWidget);
  });

  testWidgets('the words step copies them as a secret', (tester) async {
    final clip = _Clipboards(tester);
    final engine = _engine()
      ..answer('keyWords', _words)
      ..answer('checkSessionKey', KeyFoundDto.noData);
    await pumpVelvet(tester, engine, mode: DeviceMode.welcome);
    await _tapText(tester, 'Create account');
    await tester.enterText(
      find.byKey(const ValueKey('signin-server')),
      testServer,
    );
    await tester.enterText(find.byKey(const ValueKey('signin-email')), _email);
    await tester.enterText(
      find.byKey(const ValueKey('signin-password')),
      _password,
    );
    await tester.enterText(
      find.byKey(const ValueKey('repeat-password')),
      _password,
    );
    await tester.pumpAndSettle();
    await _tap(tester, find.byKey(const ValueKey('signin-submit')));
    await _tapText(tester, 'Copy');
    expect(clip.sensitive, [_words]);
    expect(clip.plain, isEmpty);
  });

  testWidgets('signed out elsewhere while open goes back to Settings', (
    tester,
  ) async {
    final app = await _signedIn(tester, _engine());
    await _openAccount(tester);
    await app.secrets.session.delete();
    app.sync.status = SyncStatus.signedOut;
    app.sync.notifyListeners();
    await tester.pumpAndSettle();
    expect(find.text('Show a setup code'), findsNothing);
    expect(
      find.text('Signed out. Sign in again to keep syncing.'),
      findsOneWidget,
    );
    expect(find.text('Sign in'), findsOneWidget);
  });

  testWidgets('a sync that adopts the key says so app-wide, once', (
    tester,
  ) async {
    final engine = _engine();
    final app = await _signedIn(tester, engine);
    // A pending key whose replacement went through.
    await app.secrets.pendingKey.write(
      PendingKeyDto(
        clientId: 'new-client',
        oldClientId: _clientId,
        key: 'n' * 43,
      ),
    );
    engine
      ..answer('me', _me(clientId: 'new-client'))
      ..answer(
        'rejoin',
        const RejoinDto(changed: true, applied: 2, leftOut: 0),
      );
    await app.sync.syncNow(reason: 'interval');
    await tester.pumpAndSettle();
    const text =
        'Your key replacement went through: this device now uses the new '
        'key. 2 changes from this device were added after the key change.';
    expect(find.text('My Tasks'), findsWidgets); // the home screen
    expect(find.text(text), findsOneWidget);
    expect(await app.secrets.encryptionKey.read(), 'n' * 43);

    // Said once: it goes, and the next sync says nothing.
    await tester.pump(const Duration(seconds: 10));
    await tester.pumpAndSettle();
    expect(find.text(text), findsNothing);
    await app.sync.syncNow(reason: 'interval');
    await tester.pumpAndSettle();
    expect(find.text(text), findsNothing);
    expect(find.textContaining('key replacement went through'), findsNothing);
  });

  testWidgets(
    'a sensitive copy with no answer yet is never overwritten by a plain one',
    (tester) async {
      // The native call is still running and sets the sensitive clip itself.
      final clip = _Clipboards(tester);
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        const MethodChannel('app.velvettasks/tz'),
        (c) => Completer<Object?>().future, // never answers
      );
      final done = copySecret('a secret');
      await tester.pump(const Duration(seconds: 3));
      await done;
      expect(clip.plain, isEmpty);
    },
  );

  testWidgets('an older app without the channel copies plainly', (
    tester,
  ) async {
    final clip = _Clipboards(tester);
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      const MethodChannel('app.velvettasks/tz'),
      (c) async => throw MissingPluginException(),
    );
    await copySecret('a secret');
    expect(clip.plain, ['a secret']);
  });

  testWidgets('a failed sensitive copy falls back to the clipboard', (
    tester,
  ) async {
    final clip = _Clipboards(tester);
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      const MethodChannel('app.velvettasks/tz'),
      (c) async => throw PlatformException(code: 'no_activity'),
    );
    await copySecret('a secret');
    expect(clip.plain, ['a secret']);
  });

  testWidgets('leaving welcome by any way calls the hook once', (tester) async {
    var left = 0;
    final app = await pumpVelvet(
      tester,
      _engine(),
      mode: DeviceMode.welcome,
      hooks: AppHooks(onLeftWelcome: () => left++),
    );
    // As a sign-in that finishes after its page was popped: the mode moves.
    app.settings.mode = DeviceMode.local;
    await tester.pumpAndSettle();
    expect(left, 1);
    app.settings.reminderMinutes = 600; // another setting: no call
    await tester.pumpAndSettle();
    expect(left, 1);
  });
}
