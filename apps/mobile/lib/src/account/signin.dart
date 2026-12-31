// The sign-in state machine: the port of the web's
// `apps/web/src/engine/signin.ts` (the CLI's `pick_key` and `signed_in`),
// function by function. The core and the stores come in as deps, so unit
// tests run it. The session it gets is held here, in memory, until every step
// succeeds; nothing is stored before, and on cancel or failure the session is
// revoked.
//
// Android differences: `store` writes the secrets to `SecretStore` and the
// account, the server, `lastClientId`, `lastUid` and `lastEmail` to `AppSettings`, then sets the mode
// synced.

import 'package:flutter/foundation.dart';

import '../core/engine.dart';
import '../rust/api/types.dart';
import '../state/secret_store.dart';
import '../state/settings.dart';
import 'session_sync.dart' show PendingOutcome, pendingOutcome;

/// Where a sign-in waits.
@immutable
sealed class SignInStep {
  const SignInStep();
}

/// This device's tasks last synced with another account ([other]: its email,
/// or null when none is stored): [SignInChoice.addLocal] or
/// [SignInChoice.removeLocal] before signing in to [email]. Asked before
/// anything is checked, uploaded or cleared; cancel stores nothing.
final class OtherAccountStep extends SignInStep {
  final String? other;
  final String email;
  const OtherAccountStep({required this.other, required this.email});

  @override
  bool operator ==(Object other) =>
      other is OtherAccountStep &&
      other.other == this.other &&
      other.email == email;

  @override
  int get hashCode => Object.hash(OtherAccountStep, other, email);

  @override
  String toString() => 'OtherAccountStep(other: $other, email: $email)';
}

/// Set up with a code: [number] is chosen on the other device; [SignIn.wait]
/// says when it was.
final class NumberStep extends SignInStep {
  final int number;
  const NumberStep(this.number);

  @override
  bool operator ==(Object other) =>
      other is NumberStep && other.number == number;

  @override
  int get hashCode => Object.hash(NumberStep, number);

  @override
  String toString() => 'NumberStep($number)';
}

/// The other device agreed: [SignIn.linked] goes on.
final class LinkedStep extends SignInStep {
  const LinkedStep();

  @override
  String toString() => 'LinkedStep()';
}

/// The account has tasks: enter its 24 words or its key. [rotated]: its key
/// was replaced on another device.
final class KeyStep extends SignInStep {
  final bool rotated;
  const KeyStep(this.rotated);

  @override
  bool operator ==(Object other) =>
      other is KeyStep && other.rotated == rotated;

  @override
  int get hashCode => Object.hash(KeyStep, rotated);

  @override
  String toString() => 'KeyStep(rotated: $rotated)';
}

/// A new key: show its [words]; [SignInChoice.wordsSaved] goes on. Holds a
/// key: never log it.
final class WordsStep extends SignInStep {
  final String words;
  const WordsStep(this.words);

  @override
  bool operator ==(Object other) => other is WordsStep && other.words == words;

  @override
  int get hashCode => Object.hash(WordsStep, words);

  @override
  String toString() => 'WordsStep(<redacted>)';
}

/// Both sides have tasks: choose a [JoinModeDto] ([JoinModeDto.rejoin] only
/// when [rejoin]).
final class QuestionStep extends SignInStep {
  final bool recommendRejoin;
  final bool rejoin;
  const QuestionStep({required this.recommendRejoin, required this.rejoin});

  @override
  bool operator ==(Object other) =>
      other is QuestionStep &&
      other.recommendRejoin == recommendRejoin &&
      other.rejoin == rejoin;

  @override
  int get hashCode => Object.hash(QuestionStep, recommendRejoin, rejoin);

  @override
  String toString() =>
      'QuestionStep(recommendRejoin: $recommendRejoin, rejoin: $rejoin)';
}

/// Signed up; the server requires a confirmed address. Everything is stored:
/// syncing starts once the address is confirmed.
final class UnconfirmedStep extends SignInStep {
  const UnconfirmedStep();

  @override
  bool operator ==(Object other) => other is UnconfirmedStep;

  @override
  int get hashCode => (UnconfirmedStep).hashCode;

  @override
  String toString() => 'UnconfirmedStep()';
}

/// Signed in. [applied]: this device's changes added after a key change (a
/// rejoin), [leftOut]: those it left out, [putBack]: changes the server had
/// lost; see [changesReport].
final class DoneStep extends SignInStep {
  final int applied;
  final int leftOut;
  final int putBack;
  const DoneStep(this.applied, [this.leftOut = 0, this.putBack = 0]);

  @override
  bool operator ==(Object other) =>
      other is DoneStep &&
      other.applied == applied &&
      other.leftOut == leftOut &&
      other.putBack == putBack;

  @override
  int get hashCode => Object.hash(DoneStep, applied, leftOut, putBack);

  @override
  String toString() => 'DoneStep($applied, $leftOut, $putBack)';
}

/// What [SignIn.continueWith] answers a step with: [wordsSaved], [upload],
/// [addLocal], [removeLocal], or a join mode ([SignInChoice.join]).
@immutable
sealed class SignInChoice {
  const SignInChoice();

  /// The new key's words are saved (the words step).
  static const wordsSaved = WordsSavedChoice();

  /// Add this device's tasks to the account being signed in to (the
  /// other-account step).
  static const addLocal = AddLocalChoice();

  /// Remove this device's tasks before signing in (the other-account step):
  /// they are cleared once the key is verified, right before joining.
  static const removeLocal = RemoveLocalChoice();

  /// How this device's tasks meet the account's (the question).
  const factory SignInChoice.join(JoinModeDto mode) = JoinChoice;
}

final class WordsSavedChoice extends SignInChoice {
  const WordsSavedChoice();

  @override
  String toString() => 'words_saved';
}

final class AddLocalChoice extends SignInChoice {
  const AddLocalChoice();

  @override
  String toString() => 'add_local';
}

final class RemoveLocalChoice extends SignInChoice {
  const RemoveLocalChoice();

  @override
  String toString() => 'remove_local';
}

final class JoinChoice extends SignInChoice {
  final JoinModeDto mode;
  const JoinChoice(this.mode);

  @override
  bool operator ==(Object other) => other is JoinChoice && other.mode == mode;

  @override
  int get hashCode => Object.hash(JoinChoice, mode);

  @override
  String toString() => mode.name;
}

/// Whether to ask what happens to this device's tasks before signing in to
/// another account (the CLI's `asks_about_other_account`): only when the
/// device has local data; both uids known: they differ; else the last client
/// id differs from the account's, unless [sameEmailAndServer] (the stored
/// account's email, ignoring case, and server are the ones being signed in
/// to: a key replacement elsewhere changed the client id, not the account).
/// A never-synced device never asks.
bool asksAboutOtherAccount({
  required bool hasLocal,
  required String? lastUid,
  required String? lastClient,
  required String? uid,
  required String clientId,
  required bool sameEmailAndServer,
}) {
  if (!hasLocal) return false;
  if (lastUid != null && uid != null) return lastUid != uid;
  return !sameEmailAndServer && lastClient != null && lastClient != clientId;
}

/// "N changes from this device were added after the key change."
String changesAdded(int n) => n == 1
    ? '1 change from this device was added after the key change.'
    : '$n changes from this device were added after the key change.';

/// "N changes from this device weren't added": what a rejoin left out.
String changesLeftOut(int n) => n == 1
    ? "1 change from this device wasn't added: the account has a newer "
          'version, or deleted it.'
    : "$n changes from this device weren't added: the account has newer "
          'versions, or deleted them.';

/// "The server was missing N changes": what this device put back.
String changesPutBack(int n) => n == 1
    ? 'The server was missing 1 change. This device put it back.'
    : 'The server was missing $n changes. This device put them back.';

/// What a sync did with this device's changes, in words; null when there is
/// nothing to say.
String? changesReport(int applied, int leftOut, [int putBack = 0]) {
  final said = [
    if (applied > 0) changesAdded(applied),
    if (leftOut > 0) changesLeftOut(leftOut),
    if (putBack > 0) changesPutBack(putBack),
  ];
  return said.isEmpty ? null : said.join(' ');
}

const _confirmOrPassword =
    "Couldn't sign in. Check your password, or confirm your email first.";
const _unreachable = "Couldn't reach that address.";
const _notVelvet = "That address isn't a Velvet server.";
const _hasTasks =
    'This account already has tasks: enter its 24 words or its key.';
const _disabled = "This account is disabled. Ask the server's operator.";

const _cancelled = 'the sign-in was cancelled';

VelvetException _cancelledError() =>
    const VelvetException('invalid_input', _cancelled);

/// Wraps an error that keeps the sign-in where it is (its session too): the
/// person can try again.
class _Stay {
  final Object error;
  const _Stay(this.error);
}

/// This device being linked with the setup code [code].
class _Joining {
  final String code;
  final String server;
  final int number;

  /// Once the other device agreed. Holds secrets: never log it.
  LinkedDto? linked;

  _Joining(this.code, this.server, this.number);
}

enum _KeySource { given, pending, stored, generated }

/// The sign-in in progress. Holds secrets: never log it.
class _Pending {
  final String server;
  final String email;
  SignedInDto signed;
  final bool signup;

  /// What it signed in with, unless another device linked it.
  final String? password;

  /// The account's id on the server, when it sent one.
  final String? uid;

  /// "Remove them from this device" was chosen: cleared once the key is
  /// verified.
  bool removeLocal = false;

  /// "Add them" was chosen: this device's tasks are another account's.
  bool addLocal = false;

  /// The key the other device sent, kept while the other-account question waits.
  String? given;

  /// This device's tasks were cleared by this sign-in.
  bool cleared = false;

  /// The server requires a confirmed address (`info.email_confirmation`);
  /// only asked on signup.
  final bool confirmation;

  /// The account as stored before this sign-in (`sameAccount` compares with
  /// it).
  final AccountRecord? before;
  String? key;
  _KeySource? source;
  KeyFoundDto? found;

  /// The step it waits at; null before the first.
  SignInStep? step;

  _Pending({
    required this.server,
    required this.email,
    required this.signed,
    required this.signup,
    required this.password,
    required this.uid,
    required this.confirmation,
    required this.before,
  });
}

int _keyFormat(int n) {
  if (n == 2) return n;
  throw VelvetException('corrupt', 'corrupt data: unknown key format $n');
}

/// The server refused the sign-in: the account needs a subscription.
class NotSubscribed extends VelvetException {
  NotSubscribed(this.subscription) : super('not_subscribed', subscription.text);

  final SubscriptionDto subscription;
}

/// The sign-in: one for the app (a sign-in started replaces the one in
/// progress and revokes its session). Every error it throws is a
/// [VelvetException] with the core's kind (and code), or the error as the core
/// or the stores threw it.
class SignIn {
  final EngineApi engine;
  final AppSettings settings;
  final SecretStore secrets;

  /// This device's name on the account's device list, asked for when a
  /// sign-in starts (the platform channel can be slow at boot).
  final Future<String> Function() deviceName;

  SignIn({
    required this.engine,
    required this.settings,
    required this.secrets,
    required this.deviceName,
  });

  _Pending? _pending;

  /// Being linked, before there is a sign-in.
  _Joining? _joining;

  /// Bumped by every cancel: a sign-in whose session was still being made
  /// when a cancel came (cancel doesn't wait for it) sees the bump and ends.
  int _cancels = 0;

  SessionConfigDto _cfgOf(_Pending p, [String? key]) => SessionConfigDto(
    server: p.server,
    token: p.signed.token,
    clientId: p.signed.clientId,
    key: key ?? p.key!,
    keyFormat: _keyFormat(p.signed.keyFormat),
  );

  /// The account stored before has this email and server.
  bool _sameAccount(_Pending p) {
    final before = p.before;
    return before != null &&
        before.email.toLowerCase() == p.email.toLowerCase() &&
        settings.serverUrl == p.server;
  }

  Future<void> _revoke(String server, String token) async {
    try {
      await engine.logout(server, token);
    } on Object {
      // Best effort: nothing refers to the session.
    }
  }

  /// Ends the sign-in in progress: its session is revoked.
  Future<void> _drop() async {
    final p = _pending;
    final j = _joining;
    _pending = null;
    _joining = null;
    if (p != null) await _revoke(p.server, p.signed.token);
    if (j?.linked case final l?) await _revoke(j!.server, l.signed.token);
  }

  /// Runs a step of the sign-in in progress. A [_Stay] error keeps it where
  /// it was; any other error ends it (revoked, nothing stored). A step that
  /// resolves done or unconfirmed ends it too.
  Future<SignInStep> _run(Future<SignInStep> Function(_Pending p) f) async {
    final p = _pending;
    if (p == null) {
      throw const VelvetException('invalid_input', 'no sign-in is in progress');
    }
    try {
      final step = await f(p);
      if (step is DoneStep || step is UnconfirmedStep) {
        if (identical(_pending, p)) _pending = null;
      } else {
        p.step = step;
      }
      return step;
    } on _Stay catch (s) {
      throw s.error;
    } on Object catch (e) {
      // Asked before the session is dropped.
      final refused = e is VelvetException && e.kind == 'not_subscribed'
          ? await _notSubscribed(p)
          : null;
      if (identical(_pending, p)) await _drop();
      if (refused != null) throw refused;
      rethrow;
    }
  }

  /// The refusal with the account's subscription, when the server tells.
  Future<NotSubscribed?> _notSubscribed(_Pending p) async {
    try {
      final me = await engine.me(p.server, p.signed.token);
      final s = me.subscription;
      return s == null ? null : NotSubscribed(s);
    } on Object {
      return null;
    }
  }

  /// Rule 1's messages for a failed `signup`, `login` or `joinStart`.
  Future<Object> _sessionError(Object e, String server) async {
    if (e is! VelvetException) return e;
    if (e.kind == 'sync_unreachable') {
      return const VelvetException('sync_unreachable', _unreachable);
    }
    if (e.kind == 'account' && (e.code?.startsWith('http_') ?? false)) {
      return VelvetException('account', _notVelvet, code: e.code);
    }
    if (e.kind == 'account' && e.code == 'wrong_credentials') {
      bool confirm;
      try {
        confirm = (await engine.accountInfo(server)).emailConfirmation;
      } on Object {
        confirm = false;
      }
      return VelvetException(
        'account',
        confirm ? _confirmOrPassword : e.message,
        code: e.code,
      );
    }
    return e;
  }

  /// Starts a sign-in with the session [get] makes, then picks its key;
  /// [given]: the one the other device sent.
  Future<SignInStep> _start(
    String server,
    String email,
    bool signup,
    Future<SignedInDto> Function() get,
    String? given, [
    String? password,
  ]) async {
    final gen = _cancels; // before _drop: a cancel while it revokes counts
    await _drop();
    SignedInDto signed;
    var confirmation = false;
    try {
      if (signup) {
        confirmation = (await engine.accountInfo(server)).emailConfirmation;
      }
      signed = await get();
    } on Object catch (e) {
      throw await _sessionError(e, server);
    }
    final uid = signed.uid;
    final before = settings.account;
    if (_cancels != gen) {
      await _revoke(server, signed.token);
      throw _cancelledError();
    }
    _pending = _Pending(
      server: server,
      email: email,
      signed: signed,
      signup: signup,
      password: password,
      uid: uid,
      confirmation: confirmation,
      before: before,
    );
    return _run((p) async {
      // Before the key step, and before anything is uploaded or cleared:
      // this device's tasks belong to another account.
      final lastEmail = settings.lastEmail;
      final ask = asksAboutOtherAccount(
        hasLocal: engine.hasLocalData(),
        lastUid: settings.lastUid,
        lastClient: settings.lastClientId,
        uid: p.uid,
        clientId: signed.clientId,
        sameEmailAndServer:
            lastEmail != null &&
            lastEmail.trim().toLowerCase() == p.email.trim().toLowerCase() &&
            settings.serverUrl == p.server,
      );
      if (ask) {
        p.given = given;
        return OtherAccountStep(other: settings.lastEmail, email: p.email);
      }
      return _pickKey(p, given);
    });
  }

  /// Rule 2: the key, first that applies.
  Future<SignInStep> _pickKey(_Pending p, String? given) async {
    final id = p.signed.clientId;
    if (given != null) return _withKey(p, given, _KeySource.given);
    final pendingKey = await secrets.pendingKey.read();
    if (pendingKey != null && pendingKey.clientId == id) {
      return _withKey(p, pendingKey.key, _KeySource.pending);
    }
    final stored = await secrets.encryptionKey.read();
    if (stored != null && p.before?.clientId == id) {
      return _withKey(p, stored, _KeySource.stored);
    }
    if (p.signup) return _generated(p);
    final before = p.before;
    if (stored != null && before != null && _sameAccount(p)) {
      final password = p.password;
      if (password != null &&
          before.clientId == settings.lastClientId &&
          await engine.knowsAccount(id, before.clientId)) {
        // The server was restored to before this device's key.
        final now = await engine.putBack(
          _cfgOf(p, stored),
          password,
          before.clientId,
        );
        p.signed = SignedInDto(
          token: p.signed.token,
          clientId: now,
          keyFormat: p.signed.keyFormat,
          uid: p.signed.uid,
        );
        return _withKey(p, stored, _KeySource.stored);
      }
      // Another device did that: the key is the same.
      KeyFoundDto? found;
      try {
        found = await engine.checkSessionKey(_cfgOf(p, stored));
      } on VelvetException {
        // Asked for below.
      }
      if (found == KeyFoundDto.unlocks) {
        return _withKey(p, stored, _KeySource.stored);
      }
    }
    // The probe reads only what the server holds: any key will do for its
    // config.
    ServerProbeDto probe;
    try {
      probe = await engine.probeSession(_cfgOf(p, engine.newKey()));
    } on VelvetException catch (e) {
      if (e.kind == 'sync_rejected') throw (await _refusal(p)) ?? e;
      rethrow;
    }
    if (probe == ServerProbeDto.noData) return _generated(p);
    if (probe == ServerProbeDto.refused) {
      // An unconfirmed or disabled account says so here; otherwise the key
      // step asks and its check explains.
      final why = await _refusal(p);
      if (why != null) throw why;
    }
    return _keyStep(p);
  }

  SignInStep _keyStep(_Pending p) {
    final before = p.before;
    final rotated =
        before != null &&
        before.clientId != p.signed.clientId &&
        _sameAccount(p);
    return KeyStep(rotated);
  }

  /// Rule 3: a new key shows its words first.
  SignInStep _generated(_Pending p) {
    final key = engine.newKey();
    p.key = key;
    p.source = _KeySource.generated;
    return WordsStep(engine.keyWords(key));
  }

  /// After the words: signup with confirmation stores everything now, else
  /// on to the check.
  Future<SignInStep> _wordsSaved(_Pending p) async {
    if (p.signup && p.confirmation) {
      // The server refuses every check until the address is confirmed. The
      // first sync after that is a join, which uploads this device's tasks
      // (lastClientId stays unset).
      await _store(p, false);
      return const UnconfirmedStep();
    }
    return _check(p);
  }

  Future<SignInStep> _withKey(_Pending p, String key, _KeySource source) {
    p.key = key;
    p.source = source;
    return _check(p);
  }

  /// Why the session route refuses (the CLI's `rejected_why`): an
  /// unconfirmed or disabled account, else null.
  Future<VelvetException?> _refusal(_Pending p) async {
    try {
      await engine.me(p.server, p.signed.token);
    } on VelvetException catch (m) {
      if (m.kind == 'email_unconfirmed') return m;
      if (m.kind == 'account' && m.code == 'account_disabled') {
        return VelvetException('account', _disabled, code: m.code);
      }
    } on Object {
      // Not a refusal it can name.
    }
    return null;
  }

  /// The error for a refused check: [_refusal]'s, else the refusal itself.
  Future<Object> _rejected(_Pending p, Object e) async =>
      (await _refusal(p)) ?? e;

  /// Rule 4: the key opens the account's data, or there is none.
  Future<SignInStep> _check(_Pending p) async {
    KeyFoundDto found;
    try {
      found = await engine.checkSessionKey(_cfgOf(p));
    } on VelvetException catch (e) {
      if (p.source == _KeySource.generated && e.kind == 'wrong_key') {
        throw const VelvetException('invalid_input', _hasTasks);
      }
      if (e.kind == 'wrong_key') {
        // An entered key stays on the key step; a key this device had moves
        // there.
        if (p.source == _KeySource.given && p.step is KeyStep) {
          throw _Stay(e);
        }
        return _keyStep(p);
      }
      if (e.kind == 'sync_rejected') throw await _rejected(p, e);
      rethrow;
    }
    if (p.source == _KeySource.generated && found == KeyFoundDto.unlocks) {
      throw const VelvetException('invalid_input', _hasTasks);
    }
    p.found = found;
    // "Remove them from this device": the key is verified, so clear right
    // before joining.
    if (p.removeLocal && !p.cleared) {
      await engine.clear();
      p.cleared = true;
    }
    return _mode(p);
  }

  /// Whether this device synced this server before (its last account, and
  /// the server setting).
  bool _syncedHere(_Pending p, String? last) =>
      last != null && settings.serverUrl == p.server;

  /// Rule 6: how this device's tasks meet the account's, when nothing was
  /// chosen.
  Future<SignInStep> _mode(_Pending p) async {
    final id = p.signed.clientId;
    // The account this replica last synced with.
    final last = p.cleared ? null : settings.lastClientId;
    // This replica synced this account before: what the server lost since, it
    // puts back.
    if (last == id || (!p.cleared && await engine.knowsAccount(id, last))) {
      return _join(p, null);
    }
    // "Add them": what a question would ask is answered (see [_join]).
    if (p.addLocal) return _join(p, null);
    final before = p.before;
    final rotated = before != null && before.clientId != id && _sameAccount(p);
    if (rotated) return _join(p, JoinModeDto.rejoin);
    final here = _syncedHere(p, last);
    final replaced =
        here && last != null && last != id && p.found == KeyFoundDto.unlocks;
    // Rejoin adds the changes since this replica last synced: a replica that
    // never synced has none to add.
    // (An own upload that stopped halfway goes on without a question.)
    final check = await engine.checkJoinSession(_cfgOf(p), last);
    if (check.ask || (replaced && !check.sameAccount)) {
      return QuestionStep(recommendRejoin: here, rejoin: last != null);
    }
    return _join(p, null);
  }

  /// Joins (rule 7 maps its refusals to steps), then stores (rule 8).
  Future<SignInStep> _join(_Pending p, JoinModeDto? mode) async {
    final cfg = _cfgOf(p);
    final last = p.cleared ? null : settings.lastClientId;
    var done = const DoneStep(0);
    try {
      if (mode == JoinModeDto.rejoin) {
        final r = await engine.rejoin(cfg);
        done = DoneStep(r.applied, r.leftOut);
      } else {
        final r = await engine.joinSession(cfg, last, mode);
        done = DoneStep(0, r.leftOut, r.putBack);
      }
    } on VelvetException catch (e) {
      if (e.code == 'other_tasks') {
        return const QuestionStep(recommendRejoin: false, rejoin: false);
      }
      if (e.kind == 'history_mismatch') {
        return const QuestionStep(recommendRejoin: true, rejoin: true);
      }
      if (e.code == 'choose_join') {
        if (p.addLocal) return _join(p, JoinModeDto.merge);
        return QuestionStep(
          recommendRejoin: _syncedHere(p, last),
          rejoin: last != null,
        );
      }
      rethrow;
    }
    await _store(p, true);
    return done;
  }

  /// Rule 8: stores the sign-in, the session last, then the mode; then
  /// settles a pending key.
  Future<void> _store(_Pending p, bool joined) async {
    // Cancelled while its join ran (cancel doesn't wait): its session is
    // revoked, so nothing may be stored.
    if (!identical(_pending, p)) throw _cancelledError();
    final id = p.signed.clientId;
    final thisAccount = _sameAccount(p); // before the server setting is written
    final format = _keyFormat(p.signed.keyFormat);
    await secrets.encryptionKey.write(p.key!);
    settings.account = AccountRecord(
      email: p.email,
      clientId: id,
      keyFormat: format,
    );
    if (joined) settings.lastClientId = id;
    settings.lastEmail = p.email;
    settings.lastUid = p.uid;
    settings.serverUrl = p.server;
    settings.serverRestored = null;
    // Cancelled while the key was written: the session is revoked, so it
    // isn't stored, and a session stored before (another account's) goes
    // too: the device reads as signed out.
    if (!identical(_pending, p)) {
      await secrets.session.delete();
      throw _cancelledError();
    }
    await secrets.session.write(p.signed.token);
    settings.mode = DeviceMode.synced;
    // Signed in from here on: what's left only warns.
    try {
      final pk = await secrets.pendingKey.read();
      if (pk != null) {
        // A pending key is settled by the account's client id; one of
        // another account is never dropped (it may be the only copy of that
        // account's new key).
        final outcome = pendingOutcome(pk.clientId, pk.oldClientId, false, id);
        if (outcome == PendingOutcome.adopt ||
            (outcome == PendingOutcome.drop && thisAccount)) {
          await secrets.pendingKey.delete();
        }
      }
    } on Object catch (e) {
      debugPrint(
        "sign-in: signed in, but couldn't tidy the secrets: ${e.runtimeType}",
      );
    }
  }

  /// What each step accepts.
  Future<SignInStep> _next(_Pending p, SignInChoice choice) async {
    _Stay refuse() => _Stay(
      VelvetException('invalid_input', "$choice doesn't answer this step"),
    );
    final step = p.step;
    switch (step) {
      case OtherAccountStep():
        if (choice is! AddLocalChoice && choice is! RemoveLocalChoice) {
          throw refuse();
        }
        p.removeLocal = choice is RemoveLocalChoice;
        p.addLocal = !p.removeLocal;
        return _pickKey(p, p.given);
      case WordsStep():
        if (choice is! WordsSavedChoice) throw refuse();
        return _wordsSaved(p);
      case QuestionStep(:final rejoin):
        if (choice is! JoinChoice ||
            (choice.mode == JoinModeDto.rejoin && !rejoin)) {
          throw refuse();
        }
        return _join(p, choice.mode);
      default:
        throw refuse();
    }
  }

  /// Signs up on [server], then picks the key (a new one on an empty
  /// account).
  Future<SignInStep> signup(
    String server,
    String email,
    String password,
    String? invite,
  ) async {
    final srv = engine.normalizeServer(server);
    final e = email.trim();
    return _start(
      srv,
      e,
      true,
      () async => engine.signup(srv, e, password, await deviceName(), invite),
      null,
    );
  }

  /// Signs in on [server] with a password; [code] once that failed with
  /// `second_step_required`: the authenticator app's, or a recovery code.
  Future<SignInStep> login(
    String server,
    String email,
    String password, [
    String? code,
  ]) async {
    final srv = engine.normalizeServer(server);
    final e = email.trim();
    return _start(
      srv,
      e,
      false,
      () async => engine.login(srv, e, password, await deviceName(), code),
      null,
      password,
    );
  }

  /// A setup code (from Settings → Account and devices → Set up another device).
  /// One the core refuses throws its error as it is.
  Future<SignInStep> redeemCode(String code) async {
    final gen = _cancels;
    await _drop();
    JoiningDto j;
    try {
      j = await engine.joinStart(code, await deviceName());
    } on Object catch (e) {
      throw await _sessionError(e, '');
    }
    if (_cancels != gen) throw _cancelledError();
    _joining = _Joining(code, j.server, j.number);
    return NumberStep(j.number);
  }

  /// Whether the other device agreed: [NumberStep] again, or [LinkedStep].
  /// It waits for the network only, so nothing else waits for it.
  Future<SignInStep> wait() async {
    final j = _joining;
    if (j == null) throw _cancelledError();
    if (j.linked != null) return const LinkedStep();
    LinkedDto? linked;
    try {
      linked = await engine.joinPoll(j.code);
    } on Object {
      if (identical(_joining, j)) _joining = null;
      rethrow;
    }
    if (linked == null) return NumberStep(j.number);
    if (!identical(_joining, j)) {
      await _revoke(j.server, linked.signed.token);
      throw _cancelledError();
    }
    j.linked = linked;
    return const LinkedStep();
  }

  /// The other device agreed: the sign-in, with the key it sent.
  Future<SignInStep> linked() async {
    final j = _joining;
    final linked = j?.linked;
    if (j == null || linked == null) throw _cancelledError();
    _joining = null;
    return _start(
      j.server,
      linked.email,
      false,
      () async => linked.signed,
      linked.key,
    );
  }

  /// At the key step: the entered key. A key the core refuses stays on the
  /// step, with its error.
  Future<SignInStep> key(String text) => _run((p) async {
    if (p.step is! KeyStep) {
      throw const _Stay(
        VelvetException('invalid_input', 'no key is asked for'),
      );
    }
    ParsedKeyDto parsed;
    try {
      parsed = engine.parseKey(text);
    } on Object catch (e) {
      throw _Stay(e);
    }
    return _withKey(p, parsed.key, _KeySource.given);
  });

  /// Answers the step the sign-in waits at.
  Future<SignInStep> continueWith(SignInChoice choice) =>
      _run((p) => _next(p, choice));

  /// Drops the sign-in in progress (its session is revoked).
  Future<void> cancel() async {
    _cancels++;
    await _drop();
  }
}
