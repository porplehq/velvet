// A booted engine with the app's own controllers, for the on-device sync and
// performance tests. Not a test file.
import 'dart:async';
import 'dart:io';

import 'package:flutter_timezone/flutter_timezone.dart';
import 'package:path_provider/path_provider.dart';
import 'package:velvet/src/account/account_service.dart';
import 'package:velvet/src/account/signin.dart';
import 'package:velvet/src/core/engine.dart';
import 'package:velvet/src/rust/api/types.dart';
import 'package:velvet/src/state/clock.dart';
import 'package:velvet/src/state/device_tz.dart';
import 'package:velvet/src/state/secret_store.dart';
import 'package:velvet/src/state/settings.dart';
import 'package:velvet/src/state/sync_controller.dart';
import 'package:timezone/data/latest.dart' as tzdata;

import 'support.dart';

export 'marker.dart';

class Rig {
  Rig(this.engine, this.settings, this.secrets, this.sync);

  final RustEngineApi engine;
  final AppSettings settings;
  final SecretStore secrets;
  final SyncController sync;

  String get today => DateTime.now().toIso8601String().substring(0, 10);

  ListViewDto view([ListKeyDto key = const ListKeyDto.myTasks()]) =>
      engine.listView(key, today);

  /// Open top-level titles, in the engine's order.
  List<String> open([ListKeyDto key = const ListKeyDto.myTasks()]) => [
    for (final n in view(key).open) n.task.title,
  ];

  /// Completed titles.
  List<String> completed([ListKeyDto key = const ListKeyDto.myTasks()]) => [
    for (final t in view(key).completed) t.title,
  ];

  /// Every title, open and completed, subtasks included.
  List<String> all([ListKeyDto key = const ListKeyDto.myTasks()]) {
    final v = view(key);
    return [
      for (final n in v.open) ...[
        n.task.title,
        for (final s in n.subtasks) s.title,
      ],
      for (final t in v.completed) t.title,
    ];
  }

  Future<String> add(String title, {WhenDto? when}) async {
    final out = await engine.exec(
      CommandDto.addTask(
        NewTaskDto(
          list: const ListKeyDto.myTasks(),
          title: title,
          details: '',
          starred: false,
          tags: const [],
          when: when,
        ),
      ),
    );
    return (out as CommandOutputDto_Task).field0;
  }

  String idOfOpen(String title) =>
      view().open.firstWhere((n) => n.task.title == title).task.id;

  /// The server of the `tool/e2e.sh` run, as the emulator reaches it.
  String get server => e2eServer();

  /// The app's sign-in machine and account ops over this rig's stores.
  late final SignIn signIn = SignIn(
    engine: engine,
    settings: settings,
    secrets: secrets,
    deviceName: () async => e2eDeviceName,
  );
  late final AccountService accounts = AccountService(
    engine: engine,
    settings: settings,
    secrets: secrets,
    sync: sync,
    signIn: signIn,
  );

  /// Every step of the last sign-in, its [DoneStep] last.
  final List<SignInStep> steps = [];

  Future<DoneStep> _signIn(
    Future<SignInStep> Function() start,
    SignInChoice? choice,
    SignInChoice? otherAccount,
  ) {
    steps.clear();
    return answerSteps(
      () => accounts.signInOp(start),
      (c) => accounts.signInOp(() => signIn.continueWith(c)),
      choice: choice,
      otherAccount: otherAccount,
      seen: steps,
    );
  }

  /// Signs in with a setup [code] as the Sign in screen does
  /// (the host chooses the number), answering each step: the words are saved,
  /// [choice] answers a question, [otherAccount] answers "this device has
  /// tasks from another account", an upload step uploads.
  Future<DoneStep> signInWithCode(
    String code, {
    SignInChoice? choice,
    SignInChoice? otherAccount,
  }) => _signIn(() => redeemForE2e(signIn, code), choice, otherAccount);

  /// Signs up on [on] (default [server]), likewise.
  Future<DoneStep> signUp(
    String email,
    String password, {
    String? on,
    SignInChoice? choice,
    SignInChoice? otherAccount,
  }) => _signIn(
    () => signIn.signup(on ?? server, email, password, null),
    choice,
    otherAccount,
  );

  /// Signs in with a password on [server], likewise.
  Future<DoneStep> logIn(
    String email,
    String password, {
    SignInChoice? choice,
    SignInChoice? otherAccount,
  }) => _signIn(
    () => signIn.login(server, email, password),
    choice,
    otherAccount,
  );

  /// One sync through the stored session, as the bridge reports it.
  Future<SyncResultDto> syncSession() =>
      syncStoredSession(engine, settings, secrets);
}

/// Opens the engine over the app's own directory, like `main()` does. One
/// engine per process: a test file runs one scenario per `flutter test` run.
Future<Rig> bootRig() async {
  await initRust();
  tzdata.initializeTimeZones();
  final support = await getApplicationSupportDirectory();
  final dir = Directory('${support.path}/velvet')..createSync(recursive: true);
  // As the app: a CI Mac's "GMT" isn't in the zone database.
  final zone = usableZone(
    (await FlutterTimezone.getLocalTimezone()).identifier,
  );
  final engine = RustEngineApi();
  await engine.open(dir.path, zone);
  final settings = await AppSettings.load();
  final secrets = SecretStore();
  final sync = SyncController(
    engine,
    settings,
    secrets,
    const Clock(),
    debounce: const Duration(milliseconds: 200),
    interval: const Duration(seconds: 3),
  );
  return Rig(engine, settings, secrets, sync);
}

/// Polls [check] every half second until it holds, for at most [within].
Future<bool> eventually(
  FutureOr<bool> Function() check, {
  Duration within = const Duration(seconds: 90),
}) async {
  final end = DateTime.now().add(within);
  while (DateTime.now().isBefore(end)) {
    if (await check()) return true;
    await Future<void>.delayed(const Duration(milliseconds: 500));
  }
  return await check();
}
