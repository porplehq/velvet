import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';
import 'package:velvet/src/core/engine.dart';
import 'package:velvet/src/rust/api/types.dart';
import 'package:velvet/src/state/settings.dart';
import 'package:velvet/src/ui/device_io.dart';

import '../support/fake_engine.dart';
import '../support/fake_io.dart';
import '../support/pump_app.dart';

const _server = 'https://tasks.example.com/sync';

/// 24 words, as the core gives them.
final _words = List.generate(24, (i) => 'word${i + 1}').join(' ');

FakeEngineApi _engine() {
  final mine = summary('My Tasks');
  return FakeEngineApi()
    ..listsResult = [mine]
    ..views[mine.key] = view(mine);
}

final _server$ = find.byKey(const ValueKey('signin-server'));
final _email = find.byKey(const ValueKey('signin-email'));
final _password = find.byKey(const ValueKey('signin-password'));
final _repeat = find.byKey(const ValueKey('repeat-password'));
final _submit = find.byKey(const ValueKey('signin-submit'));
final _keyField = find.byKey(const ValueKey('key-field'));
final _codeField = find.byKey(const ValueKey('code-field'));

Future<void> _tap(WidgetTester tester, Finder f) async {
  await tester.ensureVisible(f);
  await tester.pumpAndSettle();
  await tester.tap(f);
  await tester.pumpAndSettle();
}

Future<void> _tapText(WidgetTester tester, String text) =>
    _tap(tester, find.text(text).last);

bool _enabled(WidgetTester tester, Finder f) =>
    tester.widget<ButtonStyleButton>(f).onPressed != null;

String _text(WidgetTester tester, Finder f) =>
    tester.widget<TextField>(f).controller!.text;

/// Fills the form: the server only when given.
Future<void> _fill(
  WidgetTester tester, {
  String? server = _server,
  String email = 'me@example.com',
  String password = 'correct horse battery',
}) async {
  if (server != null) await tester.enterText(_server$, server);
  await tester.enterText(_email, email);
  await tester.enterText(_password, password);
  if (_repeat.evaluate().isNotEmpty) {
    await tester.enterText(_repeat, password);
  }
  await tester.pumpAndSettle();
}

void main() {
  testWidgets("an account with two-step sign-in asks for the code", (
    tester,
  ) async {
    const required = VelvetException(
      'account',
      'Enter the code from your authenticator app.',
      code: 'second_step_required',
    );
    final engine = _engine()
      ..fail('login', required)
      ..fail('login', required)
      ..fail(
        'login',
        const VelvetException(
          'account',
          "That code isn't right.",
          code: 'wrong_code',
        ),
      );
    await pumpVelvet(tester, engine, mode: DeviceMode.welcome);
    await _tapText(tester, 'Sign in');
    await _fill(tester);
    await _tap(tester, _submit);
    final code = find.byKey(const ValueKey('second-step-code'));
    expect(code, findsOneWidget);
    expect(find.text('Two-step sign-in'), findsOneWidget);
    expect(find.textContaining('Set up with a code'), findsOneWidget);
    expect(find.text(required.message), findsNothing);
    expect(_enabled(tester, _submit), isFalse);

    // Back returns to the password.
    await _tapText(tester, 'Back');
    expect(_text(tester, _password), 'correct horse battery');
    await _tap(tester, _submit);

    await tester.enterText(code, '123456');
    await tester.pumpAndSettle();
    await _tap(tester, _submit);
    expect(find.text("That code isn't right."), findsOneWidget);
    await tester.enterText(code, 'abcde-fghij');
    await tester.pumpAndSettle();
    await _tap(tester, _submit);
    expect(code, findsNothing);
    expect(find.text('Two-step sign-in'), findsNothing);
    expect(engine.callsTo('login').map((c) => c.args['code']), [
      null,
      null,
      '123456',
      'abcde-fghij',
    ]);
  });

  testWidgets('welcome offers create, sign in, code and local only', (
    tester,
  ) async {
    var left = 0;
    final app = await pumpVelvet(
      tester,
      _engine(),
      mode: DeviceMode.welcome,
      hooks: AppHooks(onLeftWelcome: () => left++),
    );
    expect(find.text('Welcome to Velvet'), findsOneWidget);
    expect(
      find.text(
        'Sign in to sync your tasks across devices, or use Velvet on this '
        'device only.',
      ),
      findsOneWidget,
    );
    for (final b in [
      'Create account',
      'Sign in',
      'Set up with a code',
      'Use on this device only',
    ]) {
      expect(find.text(b), findsOneWidget);
    }
    // Each opens its form; back returns.
    await _tapText(tester, 'Create account');
    expect(_password, findsOneWidget);
    await tester.pageBack();
    await tester.pumpAndSettle();
    await _tapText(tester, 'Set up with a code');
    expect(_codeField, findsOneWidget);
    await _tapText(tester, 'Back');
    expect(find.text('Welcome to Velvet'), findsOneWidget);

    await _tapText(tester, 'Use on this device only');
    expect(app.settings.mode, DeviceMode.local);
    expect(find.text('Welcome to Velvet'), findsNothing);
    expect(left, 1);
  });

  testWidgets('create account shows the words and needs the checkbox', (
    tester,
  ) async {
    final engine = _engine()
      ..answer('keyWords', _words)
      // A new account has no data for the new key.
      ..answer('checkSessionKey', KeyFoundDto.noData);
    var left = 0;
    final app = await pumpVelvet(
      tester,
      engine,
      mode: DeviceMode.welcome,
      hooks: AppHooks(onLeftWelcome: () => left++),
    );
    await _tapText(tester, 'Create account');
    await _fill(tester);
    await _tap(tester, _submit);

    final signup = engine.callsTo('signup').single;
    expect(signup.server, _server);
    expect(signup.args['email'], 'me@example.com');
    expect(signup.args['deviceName'], 'Velvet on test');
    expect(signup.args['invite'], isNull);

    expect(find.text('Your encryption key, as 24 words:'), findsOneWidget);
    expect(find.text('word1'), findsOneWidget);
    expect(find.text('24.'), findsOneWidget);
    expect(
      find.text(
        'Save these in your password manager. Without them, nobody can '
        'recover your tasks.',
      ),
      findsOneWidget,
    );
    final cont = find.widgetWithText(FilledButton, 'Continue');
    expect(_enabled(tester, cont), isFalse);
    await _tapText(tester, "I've saved them");
    expect(_enabled(tester, cont), isTrue);
    await _tap(tester, cont);

    expect(app.settings.mode, DeviceMode.synced);
    expect(app.settings.account?.email, 'me@example.com');
    expect(find.text('My Tasks'), findsWidgets); // the board
    expect(left, 1);
  });

  testWidgets('copy puts the words on the clipboard', (tester) async {
    final engine = _engine()..answer('keyWords', _words);
    String? copied;
    // Marked sensitive, through MainActivity (see account_test.dart).
    const tz = MethodChannel('app.velvettasks/tz');
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(tz, (
      call,
    ) async {
      if (call.method == 'copySensitive') {
        copied = (call.arguments as Map)['text'] as String?;
      }
      return null;
    });
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        tz,
        null,
      ),
    );
    await pumpVelvet(tester, engine, mode: DeviceMode.welcome);
    await _tapText(tester, 'Create account');
    await _fill(tester);
    await _tap(tester, _submit);
    await _tapText(tester, 'Copy');
    expect(copied, _words);
    expect(find.text('Copied'), findsOneWidget);
    await tester.pump(const Duration(seconds: 3));
    expect(find.text('Copy'), findsOneWidget);
  });

  testWidgets('the strength meter warns about a weak password and still '
      'allows it', (tester) async {
    final engine = _engine()
      ..answer(
        'strength',
        const StrengthDto(
          score: 1,
          warning: 'This is a very common password.',
          suggestions: ['Add another word or two.'],
        ),
      );
    await pumpVelvet(tester, engine, mode: DeviceMode.welcome);
    await _tapText(tester, 'Create account');
    await _fill(tester, password: 'password1');

    expect(find.text('Weak'), findsOneWidget);
    expect(find.text('This is a very common password.'), findsOneWidget);
    expect(find.text('Add another word or two.'), findsOneWidget);
    final strength = engine.callsTo('strength').last;
    expect(strength.args['password'], 'password1');
    expect(strength.args['inputs'], ['me@example.com', 'me']);
    expect(_enabled(tester, _submit), isTrue);
    await _tap(tester, _submit);
    expect(engine.callsTo('signup'), hasLength(1));
  });

  testWidgets("under 8 characters can't submit", (tester) async {
    final engine = _engine();
    await pumpVelvet(tester, engine, mode: DeviceMode.welcome);
    await _tapText(tester, 'Create account');
    await _fill(tester, password: 'short12');
    expect(find.text('At least 8 characters.'), findsOneWidget);
    expect(_enabled(tester, _submit), isFalse);
    expect(engine.callsTo('strength'), isEmpty);
    await tester.enterText(_password, 'short123');
    await tester.pumpAndSettle();
    expect(find.text('At least 8 characters.'), findsNothing);
    expect(find.text('Strong'), findsOneWidget);
    expect(_enabled(tester, _submit), isFalse);
    // Not the same yet: said once the field is left.
    final differ = find.text("The passwords don't match.");
    await tester.enterText(_repeat, 'short1');
    await tester.pumpAndSettle();
    expect(differ, findsNothing);
    FocusManager.instance.primaryFocus?.unfocus();
    await tester.pumpAndSettle();
    expect(differ, findsOneWidget);
    await tester.enterText(_repeat, 'short123');
    await tester.pumpAndSettle();
    expect(differ, findsNothing);
    expect(_enabled(tester, _submit), isTrue);
  });

  testWidgets('create shows the invite field and a closed server', (
    tester,
  ) async {
    final engine = _engine()
      ..answer(
        'accountInfo',
        const ServerInfoDto(
          signup: 'invite',
          smtp: false,
          emailConfirmation: false,
          version: 't',
          push: false,
        ),
      )
      ..answer(
        'accountInfo',
        const ServerInfoDto(
          signup: 'closed',
          smtp: false,
          emailConfirmation: false,
          version: 't',
          push: false,
        ),
      );
    await pumpVelvet(
      tester,
      engine,
      mode: DeviceMode.welcome,
      serverUrl: _server,
    );
    await _tapText(tester, 'Create account');
    // Prefilled with the last used server, whose info is asked at once.
    expect(_text(tester, _server$), _server);
    expect(find.text('Invite code'), findsOneWidget);
    await tester.enterText(_server$, 'https://closed.example.com');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(find.text('Invite code'), findsNothing);
    expect(find.text("This server doesn't take new accounts."), findsOneWidget);
    await _fill(tester, server: null);
    expect(_enabled(tester, _submit), isFalse);
  });

  testWidgets('sign in with the words reaches the board', (tester) async {
    final engine = _engine();
    var left = 0;
    final app = await pumpVelvet(
      tester,
      engine,
      mode: DeviceMode.welcome,
      hooks: AppHooks(onLeftWelcome: () => left++),
    );
    await _tapText(tester, 'Sign in');
    final server = tester.widget<TextField>(_server$);
    expect(server.keyboardType, TextInputType.url);
    expect(server.decoration?.hintText, _server);
    expect(tester.widget<TextField>(_password).obscureText, isTrue);
    expect(_enabled(tester, _submit), isFalse);
    await _fill(tester);
    await _tap(tester, _submit);

    final login = engine.callsTo('login').single;
    expect(login.server, _server);
    expect(login.args['password'], 'correct horse battery');
    expect(
      find.text(
        'Enter your encryption key: the 24 words, or the 43-character key.',
      ),
      findsOneWidget,
    );
    await tester.enterText(_keyField, _words);
    await tester.pumpAndSettle();
    await _tapText(tester, 'Continue');

    expect(engine.callsTo('parseKey').single.args['text'], _words);
    expect(app.settings.mode, DeviceMode.synced);
    expect(await app.secrets.encryptionKey.read(), _words);
    expect(find.text('My Tasks'), findsWidgets);
    expect(left, 1);
  });

  testWidgets('without a subscription it offers the page, signed out', (
    tester,
  ) async {
    final engine = _engine()
      ..meResult = const MeDto(
        email: 'me@example.com',
        emailVerified: true,
        clientId: 'fake-client',
        keyFormat: 2,
        subscription: SubscriptionDto(
          text: 'Subscribe to sync.',
          button: 'Subscribe',
          page: 'https://velvet.example/#/billing',
        ),
      )
      ..fail(
        'probeSession',
        const VelvetException('not_subscribed', 'refused'),
      );
    final io = FakeDeviceIo();
    final app = await pumpVelvet(
      tester,
      engine,
      mode: DeviceMode.welcome,
      io: io,
    );
    await _tapText(tester, 'Sign in');
    await _fill(tester);
    await _tap(tester, _submit);
    expect(find.text('Subscribe to sync.'), findsOneWidget);
    expect(engine.callsTo('logout'), hasLength(1));
    expect(app.settings.mode, DeviceMode.welcome);
    await _tapText(tester, 'Subscribe');
    expect(io.opened, [Uri.parse('https://velvet.example/#/billing')]);
  });

  testWidgets('a rejoin says how many changes it added', (tester) async {
    final engine = _engine()
      ..answer(
        'checkJoinSession',
        const JoinCheckDto(
          ask: true,
          sameAccount: false,
          remoteTasks: 2,
          localTasks: 3,
        ),
      )
      ..answer(
        'rejoin',
        const RejoinDto(changed: true, applied: 3, leftOut: 0),
      );
    final app = await pumpVelvet(
      tester,
      engine,
      mode: DeviceMode.welcome,
      lastClientId: 'old-client',
    );
    await _tapText(tester, 'Sign in');
    await _fill(tester);
    await _tap(tester, _submit);
    await tester.enterText(_keyField, _words);
    await tester.pumpAndSettle();
    await _tapText(tester, 'Continue');

    expect(find.text("Add this device's changes"), findsOneWidget);
    expect(find.text('Merge'), findsOneWidget);
    expect(find.text("Keep the server's tasks"), findsOneWidget);

    await _tapText(tester, "Add this device's changes");
    await _tapText(tester, 'Continue');
    expect(engine.callsTo('rejoin'), hasLength(1));
    expect(app.settings.mode, DeviceMode.synced);
    expect(
      find.text('3 changes from this device were added after the key change.'),
      findsOneWidget,
    );
  });

  testWidgets('the key field turns off autocorrect', (tester) async {
    await pumpVelvet(tester, _engine(), mode: DeviceMode.welcome);
    void secret(Finder f) {
      final t = tester.widget<TextField>(f);
      expect(t.autocorrect, isFalse);
      expect(t.enableSuggestions, isFalse);
      expect(t.textCapitalization, TextCapitalization.none);
      expect(t.keyboardType, TextInputType.visiblePassword);
    }

    await _tapText(tester, 'Set up with a code');
    expect(
      find.text(
        'On your signed-in device, open Settings → Account and devices → '
        'Set up another device. Then paste the code here.',
      ),
      findsOneWidget,
    );
    secret(_codeField);
    await _tapText(tester, 'Back');
    await _tapText(tester, 'Sign in');
    await _fill(tester);
    await _tap(tester, _submit);
    secret(_keyField);
  });

  testWidgets('a key pasted one word per line keeps its word breaks', (
    tester,
  ) async {
    final engine = _engine();
    await pumpVelvet(tester, engine, mode: DeviceMode.welcome);
    await _tapText(tester, 'Sign in');
    await _fill(tester);
    await _tap(tester, _submit);
    var clip = '';
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(SystemChannels.platform, (c) async {
      if (c.method == 'Clipboard.getData') return {'text': clip};
      if (c.method == 'Clipboard.hasStrings') return {'value': true};
      return null;
    });
    addTearDown(
      () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
    );
    Future<void> paste(String text) async {
      clip = text;
      await tester.longPress(_keyField);
      await tester.pump(const Duration(milliseconds: 500));
      await tester.tap(find.text('Paste'));
      await tester.pump(const Duration(milliseconds: 500));
    }

    await paste('a\nb');
    expect(tester.widget<TextField>(_keyField).controller!.text, 'a b');
    await tester.enterText(_keyField, '');
    await paste(_words.replaceAll(' ', '\n'));
    await _tapText(tester, 'Continue');
    expect(engine.callsTo('parseKey').single.args['text'], _words);
  });

  testWidgets('key_field_is_obscured_with_toggle', (tester) async {
    await pumpVelvet(tester, _engine(), mode: DeviceMode.welcome);
    await _tapText(tester, 'Sign in');
    await _fill(tester);
    await _tap(tester, _submit);
    expect(tester.widget<TextField>(_keyField).obscureText, isTrue);
    await tester.tap(find.byTooltip('Show key'));
    await tester.pump();
    expect(tester.widget<TextField>(_keyField).obscureText, isFalse);
    await tester.tap(find.byTooltip('Hide key'));
    await tester.pump();
    expect(tester.widget<TextField>(_keyField).obscureText, isTrue);
  });

  testWidgets('the key step explains wrong input', (tester) async {
    final engine = _engine()
      ..fail(
        'parseKey',
        const VelvetException(
          'invalid_input',
          "invalid key: these words have a typo: the checksum "
              "doesn't match",
        ),
      )
      ..fail(
        'parseKey',
        const VelvetException(
          'invalid_input',
          'invalid key: this is a setup code: use it to set '
              'up the device, not as a key',
        ),
      )
      ..fail(
        'checkSessionKey',
        const VelvetException(
          'wrong_key',
          "This key doesn't unlock this account's tasks.",
        ),
      );
    final app = await pumpVelvet(tester, engine, mode: DeviceMode.welcome);
    await _tapText(tester, 'Sign in');
    await _fill(tester);
    await _tap(tester, _submit);

    Future<void> tryKey(String text, String error) async {
      await tester.enterText(_keyField, text);
      await tester.pumpAndSettle();
      await _tapText(tester, 'Continue');
      expect(find.text(error), findsOneWidget);
      expect(_keyField, findsOneWidget); // still on the key step
    }

    await tryKey(
      'typo words',
      "That isn't a valid key (these words have a typo: the checksum doesn't "
          'match).',
    );
    await tryKey(
      'velvettasks://pair?x',
      "That isn't a valid key (this is a setup code: use it to set up the "
          'device, not as a key).',
    );
    await tryKey(
      'other words',
      "This key doesn't unlock this account's tasks.",
    );
    // The session stays for the next try.
    expect(engine.callsTo('logout'), isEmpty);
    await tester.enterText(_keyField, _words);
    await tester.pumpAndSettle();
    await _tapText(tester, 'Continue');
    expect(app.settings.mode, DeviceMode.synced);
  });

  testWidgets('a scanned code signs in', (tester) async {
    final engine = _engine()
      ..answer('joinStart', const JoiningDto(server: _server, number: 64));
    final io = FakeDeviceIo()..scanned = 'velvettasks://pair?scanned';
    final app = await pumpVelvet(
      tester,
      engine,
      mode: DeviceMode.welcome,
      io: io,
    );
    await _tapText(tester, 'Set up with a code');
    await _tapText(tester, 'Scan a QR code');

    expect(
      engine.callsTo('joinStart').single.args['code'],
      'velvettasks://pair?scanned',
    );
    expect(find.text('Choose this number on your other device.'), findsOne);
    expect(find.text('64'), findsOneWidget);
    // Not yet; then the other device agreed.
    await tester.pump(const Duration(seconds: 2));
    expect(find.text('64'), findsOneWidget);
    engine.answer(
      'joinPoll',
      LinkedDto(
        signed: engine.signedInResult,
        key: 'raw-key',
        email: 'ana@example.com',
      ),
    );
    await tester.pump(const Duration(seconds: 2));
    await tester.pumpAndSettle();
    expect(app.settings.mode, DeviceMode.synced);
    expect(await app.secrets.encryptionKey.read(), 'raw-key');
    expect(find.text('My Tasks'), findsWidgets);
  });

  testWidgets("a refused setup code shows the core's message", (tester) async {
    final engine = _engine()
      ..fail(
        'joinStart',
        const VelvetException(
          'invalid_input',
          'invalid setup code: not a Velvet setup code',
        ),
      );
    final app = await pumpVelvet(tester, engine, mode: DeviceMode.welcome);
    await _tapText(tester, 'Set up with a code');
    await tester.enterText(_codeField, 'velvettasks://join?legacy');
    await tester.pumpAndSettle();
    await _tap(tester, _submit);

    expect(
      find.text("That isn't a valid setup code (not a Velvet setup code)."),
      findsOneWidget,
    );
    expect(_codeField, findsOneWidget); // still on the code form
    expect(engine.callsTo('joinPoll'), isEmpty);
    expect(engine.callsTo('login'), isEmpty);
    expect(app.settings.mode, DeviceMode.welcome);
  });

  testWidgets('back after the session exists cancels the sign-in', (
    tester,
  ) async {
    final engine = _engine();
    final app = await pumpVelvet(tester, engine, mode: DeviceMode.welcome);
    await _tapText(tester, 'Sign in');
    await _fill(tester);
    await _tap(tester, _submit);
    expect(_keyField, findsOneWidget);

    // Cancel: back to the form, the session revoked.
    await _tapText(tester, 'Cancel');
    expect(_keyField, findsNothing);
    expect(_submit, findsOneWidget);
    expect(engine.callsTo('logout').single.args['token'], 'fake-token');

    // System back from a step does the same.
    await _tap(tester, _submit);
    expect(_keyField, findsOneWidget);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(_keyField, findsNothing);
    expect(engine.callsTo('logout'), hasLength(2));

    // The app bar's back from a step does the same.
    await _tap(tester, _submit);
    expect(_keyField, findsOneWidget);
    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(_keyField, findsNothing);
    expect(engine.callsTo('logout'), hasLength(3));

    // The page going away with a session cancels it too.
    await _tap(tester, _submit);
    expect(_keyField, findsOneWidget);
    GoRouter.of(tester.element(_keyField)).go('/welcome');
    await tester.pumpAndSettle();
    expect(find.text('Welcome to Velvet'), findsOneWidget);
    expect(engine.callsTo('logout'), hasLength(4));
    expect(app.settings.mode, DeviceMode.welcome);
    expect(await app.secrets.session.read(), isNull);
  });

  testWidgets('an unreachable server says so and keeps the form', (
    tester,
  ) async {
    final engine = _engine()
      ..fail(
        'login',
        const VelvetException('sync_unreachable', 'sync server unreachable: x'),
      );
    final app = await pumpVelvet(tester, engine, mode: DeviceMode.welcome);
    await _tapText(tester, 'Sign in');
    await _fill(tester);
    await _tap(tester, _submit);
    expect(find.text("Couldn't reach that address."), findsOneWidget);
    expect(find.byType(AlertDialog), findsNothing);
    expect(_text(tester, _server$), _server);
    expect(_text(tester, _email), 'me@example.com');
    expect(_text(tester, _password), 'correct horse battery');
    expect(_enabled(tester, _submit), isTrue);
    expect(app.settings.mode, DeviceMode.welcome);
  });

  testWidgets('forgot password sends the reset link', (tester) async {
    final engine = _engine()
      ..serverInfoResult = const ServerInfoDto(
        signup: 'open',
        smtp: true,
        emailConfirmation: false,
        version: 't',
        push: false,
      );
    await pumpVelvet(
      tester,
      engine,
      mode: DeviceMode.welcome,
      serverUrl: _server,
    );
    await _tapText(tester, 'Sign in');
    await tester.enterText(_email, 'me@example.com');
    await tester.pumpAndSettle();
    await _tapText(tester, 'Forgot password?');
    final reset = engine.callsTo('resetRequest').single;
    expect(reset.server, _server);
    expect(reset.args['email'], 'me@example.com');
    expect(
      find.text('If that address has an account, we sent it a link.'),
      findsOneWidget,
    );
  });

  testWidgets('a server that sells sync asks for the age first', (
    tester,
  ) async {
    final engine = _engine()
      ..serverInfoResult = const ServerInfoDto(
        signup: 'open',
        smtp: true,
        emailConfirmation: true,
        version: 't',
        push: false,
        billing: true,
      );
    await pumpVelvet(
      tester,
      engine,
      mode: DeviceMode.welcome,
      serverUrl: _server,
    );
    await _tapText(tester, 'Create account');
    await _fill(tester);
    expect(_enabled(tester, _submit), isFalse);
    await _tapText(tester, "I'm 16 or older.");
    expect(_enabled(tester, _submit), isTrue);
  });

  testWidgets('the age is asked when the server does not say what it sells', (
    tester,
  ) async {
    final engine = _engine()
      ..fail('accountInfo', const VelvetException('network', 'x'));
    await pumpVelvet(
      tester,
      engine,
      mode: DeviceMode.welcome,
      serverUrl: _server,
    );
    await _tapText(tester, 'Create account');
    await _fill(tester, server: null);
    expect(_enabled(tester, _submit), isFalse);
    await _tapText(tester, "I'm 16 or older.");
    expect(_enabled(tester, _submit), isTrue);
  });

  testWidgets('signup with confirmation waits for the address', (tester) async {
    final engine = _engine()
      ..serverInfoResult = const ServerInfoDto(
        signup: 'open',
        smtp: true,
        emailConfirmation: true,
        version: 't',
        push: false,
      )
      ..answer('keyWords', _words);
    var left = 0;
    final app = await pumpVelvet(
      tester,
      engine,
      mode: DeviceMode.welcome,
      hooks: AppHooks(onLeftWelcome: () => left++),
    );
    await _tapText(tester, 'Create account');
    await _fill(tester);
    await _tap(tester, _submit);
    await _tapText(tester, "I've saved them");
    await _tapText(tester, 'Continue');
    expect(
      find.text(
        'Confirm your email to start syncing. Your tasks are safe on this '
        'device.',
      ),
      findsOneWidget,
    );
    expect(app.settings.mode, DeviceMode.synced);
    await _tapText(tester, 'Continue');
    expect(find.text('My Tasks'), findsWidgets);
    expect(left, 1);
  });

  testWidgets('other_account_dialog_shows_the_copy', (tester) async {
    final engine = _engine()..hasLocalDataResult = true;
    final app = await pumpVelvet(
      tester,
      engine,
      mode: DeviceMode.welcome,
      lastClientId: '33333333-3333-4333-8333-333333333333',
    );
    app.settings.lastEmail = 'first@example.test';
    await _tapText(tester, 'Sign in');
    await _fill(tester, email: 'me@example.com');
    await _tap(tester, _submit);
    expect(find.text('This device has tasks from another account'), findsOne);
    expect(
      find.text(
        'The tasks on this device last synced with first@example.test. '
        'What should happen to them before you sign in to me@example.com?',
      ),
      findsOneWidget,
    );
    expect(find.text('Add them to me@example.com'), findsOneWidget);
    expect(find.text('Remove them from this device'), findsOneWidget);
    expect(find.text('Cancel'), findsOneWidget);
    // Nothing was checked or cleared before the answer.
    expect(engine.callsTo('checkSessionKey'), isEmpty);
    expect(engine.callsTo('clear'), isEmpty);
    await _tapText(tester, 'Cancel');
    expect(engine.callsTo('logout'), hasLength(1));
    expect(app.settings.mode, DeviceMode.welcome);
  });

  testWidgets('removing this device\'s tasks asks first', (tester) async {
    final engine = _engine()..hasLocalDataResult = true;
    final app = await pumpVelvet(
      tester,
      engine,
      mode: DeviceMode.welcome,
      lastClientId: '33333333-3333-4333-8333-333333333333',
    );
    app.settings.lastEmail = 'first@example.test';
    await _tapText(tester, 'Sign in');
    await _fill(tester, email: 'me@example.com');
    await _tap(tester, _submit);
    await _tapText(tester, 'Remove them from this device');
    expect(find.text("Remove this device's tasks?"), findsOneWidget);
    expect(
      find.textContaining('Changes that never synced are lost.'),
      findsOneWidget,
    );
    expect(find.text('Export'), findsOneWidget);
    // Cancel goes back to the question, still unanswered.
    await _tap(
      tester,
      find.descendant(
        of: find.byType(AlertDialog),
        matching: find.text('Cancel'),
      ),
    );
    expect(find.text('Remove them from this device'), findsOneWidget);
    // Confirmed: on to the key step; nothing is cleared before the key.
    await _tapText(tester, 'Remove them from this device');
    await _tapText(tester, 'Remove tasks');
    expect(find.text('Remove them from this device'), findsNothing);
    expect(engine.callsTo('clear'), isEmpty);
  });
}
