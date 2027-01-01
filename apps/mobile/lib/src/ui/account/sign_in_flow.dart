// Sign in, create an account, or set up with a code; then every step the
// sign-in machine ([SignIn]) asks for, until it is done. The port of the
// web's `apps/web/src/account/SignInFlow.tsx`, copy included. Every step runs
// through [AccountService.signInOp] (sync held). Nothing is stored until the
// machine says done (or unconfirmed); leaving with a sign-in in progress
// cancels it.

import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../account/account_service.dart'
    show busyText, replacedElsewhereText;
import '../../account/signin.dart';
import '../../core/engine.dart';
import '../error_text.dart';
import '../../rust/api/types.dart';
import '../onboarding/mismatch_choices.dart'
    show keepServerHelp, mergeHelp, rejoinHelp, rejoinLabel;
import '../common/inline_error.dart';
import '../common/undo_snackbar.dart';
import '../scope.dart';
import '../settings/export.dart';
import '../common/copy_secret.dart';
import '../theme.dart';
import 'code_entry.dart';
import 'pair_panel.dart' show linkPollEvery;
import 'password_prompt.dart' show confirm;
import 'strength_meter.dart';
import 'subscription_panel.dart';
import 'words_grid.dart';

/// Which form the flow opens on.
enum SignInStart { signIn, create, code }

/// The words step's warning, as the web's.
const saveWordsText =
    'Save these in your password manager. Without them, nobody can recover '
    'your tasks.';

/// The server field's hint.
const serverHint = 'https://tasks.example.com/sync';

/// One answer to "what should happen to the tasks on this device?".
class JoinOption {
  const JoinOption(this.mode, this.label, this.help);
  final JoinModeDto mode;
  final String label;
  final String help;
}

/// The join choices, the web's `CHOICES`.
const joinOptions = [
  JoinOption(JoinModeDto.merge, 'Merge', mergeHelp),
  JoinOption(JoinModeDto.keepRemote, "Keep the server's tasks", keepServerHelp),
];

/// The rejoin choice, the web's `REJOIN`: first, when the sign-in offers it.
const rejoinOption = JoinOption(JoinModeDto.rejoin, rejoinLabel, rejoinHelp);

/// A failed sign-in op as a sentence (the web's `signInErrorText`): "invalid
/// key: …" becomes "That isn't a valid key (…).", a bad setup code
/// likewise; other invalid input reads as a sentence; anything else keeps
/// its message. Only ever the exception's message.
String signInErrorText(Object e) {
  if (e is! VelvetException) return "Couldn't sign in. Try again.";
  if (e.code == 'busy') return busyText;
  final m = e.message;
  final key = RegExp(
    r'^invalid key: (.*)$',
    dotAll: true,
  ).firstMatch(m)?.group(1);
  if (key != null) return "That isn't a valid key ($key).";
  final code = RegExp(
    r'^invalid setup code: (.*)$',
    dotAll: true,
  ).firstMatch(m)?.group(1);
  if (code != null) return "That isn't a valid setup code ($code).";
  return errorSentence(e);
}

/// The whole flow as a page: the form [start] names, then the steps.
/// [server] fills the server field (the last used server); [fixedServer]
/// makes it read-only (signing in again to this device's account). [onDone]
/// runs once the device is signed in (or signed up, waiting for the address
/// to be confirmed), with the done step's `applied`; a positive one is shown
/// in a snackbar first. Back from a step returns to its form (the sign-in is
/// cancelled); back from a form leaves the page.
class SignInFlow extends StatefulWidget {
  const SignInFlow({
    super.key,
    required this.start,
    this.server,
    this.email,
    this.fixedServer = false,
    required this.onDone,
  });

  final SignInStart start;
  final String? server;
  final String? email;
  final bool fixedServer;
  final void Function(int applied) onDone;

  @override
  State<SignInFlow> createState() => _SignInFlowState();
}

class _SignInFlowState extends State<SignInFlow> {
  late final SignInStart _form = widget.start;
  late final _server = TextEditingController(text: widget.server ?? '');
  late final _email = TextEditingController(text: widget.email ?? '');
  final _password = TextEditingController();
  final _repeated = TextEditingController();
  final _invite = TextEditingController();
  final _code = TextEditingController();
  final _secondCode = TextEditingController();

  /// The password was right; the account asks for a code too.
  bool _second = false;
  final _serverFocus = FocusNode();

  /// What the server in the field offers (signup policy, SMTP), and for which
  /// server text.
  ({String server, ServerInfoDto info})? _info;

  /// A step the machine waits at, or [UnconfirmedStep]; null on a form.
  SignInStep? _step;
  bool _busy = false;

  /// "I'm 16 or older." Not sent or kept.
  bool _ofAge = false;
  String? _error;

  /// The account that was refused for want of a subscription.
  SubscriptionDto? _unsubscribed;
  _Forgot _forgot = _Forgot.idle;

  /// Bumped by every op, by Back and by dispose: an answer for an older one
  /// is dropped.
  int _gen = 0;

  /// The machine holds a sign-in for this flow (a session).
  bool _active = false;

  late final VelvetScope _scope;
  bool _started = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_started) return;
    _started = true;
    _scope = VelvetScope.of(context);
    _serverFocus.addListener(() {
      if (!_serverFocus.hasFocus) _loadInfo();
    });
    _loadInfo();
  }

  @override
  void dispose() {
    _gen++;
    if (_active) {
      _active = false;
      unawaited(_scope.signIn.cancel());
    }
    _server.dispose();
    _email.dispose();
    _password.dispose();
    _repeated.dispose();
    _invite.dispose();
    _code.dispose();
    _secondCode.dispose();
    _serverFocus.dispose();
    super.dispose();
  }

  /// The server text whose info was asked for last.
  String? _infoAsked;

  /// Asks what the server in the field offers, once per server text; only
  /// the latest answer counts.
  Future<void> _loadInfo() async {
    final server = _server.text;
    if (server.trim().isEmpty || server == _infoAsked) return;
    _infoAsked = server;
    try {
      final info = await _scope.accounts.serverInfo(server);
      if (mounted && _infoAsked == server) {
        setState(() => _info = (server: server, info: info));
      }
    } on Object {
      if (!mounted || _infoAsked != server) return;
      _infoAsked = null; // asked again on the next blur or submit
      setState(() => _info = null);
    }
  }

  /// The server's info when it is for the text in the field.
  ServerInfoDto? get _known =>
      _info != null && _info!.server == _server.text ? _info!.info : null;

  /// "Remove them from this device", after a confirmation: changes that never
  /// synced are lost.
  Future<void> _removeLocal(String email) async {
    final sure = await confirm(
      context,
      title: "Remove this device's tasks?",
      message:
          "This device's tasks are removed before you sign in to $email. "
          'Changes that never synced are lost. Export them first if you need '
          'them.',
      confirmLabel: 'Remove tasks',
      destructive: true,
      extra: const ExportButton(),
    );
    if (!sure || !mounted) return;
    _run((s) => s.continueWith(SignInChoice.removeLocal));
  }

  void _cancelSignIn() {
    _active = false;
    unawaited(_scope.signIn.cancel());
  }

  void _land(SignInStep next) {
    switch (next) {
      case DoneStep(:final applied, :final leftOut, :final putBack):
        _active = false;
        final report = changesReport(applied, leftOut, putBack);
        if (report != null) {
          final messenger = ScaffoldMessenger.maybeOf(context);
          if (messenger != null) showNote(messenger, report);
        }
        widget.onDone(applied);
      case UnconfirmedStep():
        _active = false;
        setState(() => _step = next);
      default:
        _active = true;
        setState(() => _step = next);
    }
  }

  Future<void> _run(Future<SignInStep> Function(SignIn s) op) async {
    final mine = ++_gen;
    final at = _step;
    final scope = _scope;
    setState(() {
      _busy = true;
      _error = null;
      _unsubscribed = null;
    });
    try {
      final next = await scope.accounts.signInOp(() => op(scope.signIn));
      if (mine != _gen) {
        // Backed out while it ran: a session it made is dropped. One that
        // finished first signed this device in: say so (unless the flow is
        // gone), rather than leave a form up.
        if (next is DoneStep) {
          if (mounted) _land(next);
        } else if (next is! UnconfirmedStep) {
          unawaited(scope.signIn.cancel());
        }
        return;
      }
      if (mounted) _land(next);
    } on Object catch (e) {
      if (mine != _gen || !mounted) return;
      if (e is VelvetException && e.code == 'second_step_required') {
        _secondCode.clear();
        setState(() => _second = true);
        return;
      }
      // A mistyped or wrong key keeps the key step (and its session); any
      // other failure ended the sign-in.
      final kind = e is VelvetException ? e.kind : null;
      final stays =
          at is KeyStep && (kind == 'invalid_input' || kind == 'wrong_key');
      final ended = !stays && at != null;
      if (ended) _cancelSignIn();
      setState(() {
        _error = signInErrorText(e);
        _unsubscribed = e is NotSubscribed ? e.subscription : null;
        if (ended) _step = null;
      });
    } finally {
      if (mine == _gen && mounted) setState(() => _busy = false);
    }
  }

  /// At the [NumberStep]: goes on once the other device agreed; an error ends
  /// it.
  Future<void> _wait() async {
    final mine = _gen;
    try {
      final next = await _scope.signIn.wait();
      if (mine != _gen || !mounted || next is! LinkedStep) return;
      setState(() => _step = next);
      unawaited(_run((s) => s.linked()));
    } on Object catch (e) {
      if (mine != _gen || !mounted) return;
      _active = false;
      setState(() {
        _step = null;
        _error = signInErrorText(e);
      });
    }
  }

  /// Whether Back may run now: not while a step's op runs (cancelling a
  /// join midway can leave the server's tasks changed with this device not
  /// signed in).
  bool get _canBack => !(_busy && _step != null);

  /// Back: from a step to its form (the sign-in is dropped), from a form
  /// out of the flow; from unconfirmed (everything is stored) to done.
  void _back() {
    if (!_canBack) return;
    final step = _step;
    if (step is UnconfirmedStep) {
      widget.onDone(0);
      return;
    }
    _gen++;
    final wasActive = _active;
    if (wasActive) _cancelSignIn();
    if (step != null) {
      setState(() {
        _busy = false;
        _error = null;
        _step = null;
        _second = false;
      });
      return;
    }
    if (_second) {
      setState(() {
        _busy = false;
        _error = null;
        _second = false;
      });
      return;
    }
    setState(() {
      _busy = false;
      _error = null;
    });
    Navigator.of(context).pop();
  }

  Future<void> _forgotPassword() async {
    setState(() {
      _forgot = _Forgot.sending;
      _error = null;
    });
    try {
      await _scope.accounts.resetRequest(_server.text, _email.text.trim());
      if (mounted) setState(() => _forgot = _Forgot.sent);
    } on Object catch (e) {
      if (!mounted) return;
      setState(() {
        _forgot = _Forgot.idle;
        _error = signInErrorText(e);
      });
    }
  }

  String get _title => switch (_form) {
    SignInStart.signIn =>
      _second && _step == null ? 'Two-step sign-in' : 'Sign in',
    SignInStart.create => 'Create account',
    SignInStart.code => 'Set up with a code',
  };

  @override
  Widget build(BuildContext context) {
    final onForm = _step == null;
    return PopScope(
      canPop: false,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop) _back();
      },
      child: Scaffold(
        backgroundColor: cardColor(Theme.of(context).colorScheme),
        appBar: AppBar(
          title: Text(_title),
          automaticallyImplyLeading: false,
          leading: _step is UnconfirmedStep
              ? null
              : BackButton(onPressed: _canBack ? _back : null),
        ),
        body: SafeArea(
          child: AutofillGroup(
            child: ListView(
              padding: const EdgeInsets.all(24),
              children: onForm ? _formChildren() : _stepChildren(_step!),
            ),
          ),
        ),
      ),
    );
  }

  List<Widget> _feedback(String busyText) => [
    if (_busy) BusyStatus(busyText),
    if (_error case final e?) InlineError(e),
    if (_unsubscribed case final s?)
      SubscriptionPanel(subscription: s, onReturn: () {}, showText: false),
  ];

  Widget _buttons(Widget primary, {String back = 'Back'}) => Padding(
    padding: const EdgeInsets.only(top: 16),
    child: Wrap(
      alignment: WrapAlignment.end,
      spacing: 8,
      runSpacing: 8,
      children: [
        TextButton(onPressed: _canBack ? _back : null, child: Text(back)),
        primary,
      ],
    ),
  );

  // ---- the forms ----

  Widget get _serverField => TextField(
    key: const ValueKey('signin-server'),
    controller: _server,
    focusNode: _serverFocus,
    enabled: !_busy,
    readOnly: widget.fixedServer,
    keyboardType: TextInputType.url,
    autocorrect: false,
    enableSuggestions: false,
    textInputAction: TextInputAction.next,
    onChanged: (_) => setState(() {}),
    onSubmitted: (_) => _loadInfo(),
    decoration: const InputDecoration(
      labelText: 'Server',
      hintText: serverHint,
      border: OutlineInputBorder(),
    ),
  );

  Widget get _emailField => TextField(
    key: const ValueKey('signin-email'),
    controller: _email,
    enabled: !_busy,
    keyboardType: TextInputType.emailAddress,
    autocorrect: false,
    enableSuggestions: false,
    textInputAction: TextInputAction.next,
    autofillHints: const [AutofillHints.username, AutofillHints.email],
    onChanged: (_) => setState(() => _forgot = _Forgot.idle),
    decoration: const InputDecoration(
      labelText: 'Email',
      border: OutlineInputBorder(),
    ),
  );

  Widget _passwordField(bool create) => TextField(
    key: const ValueKey('signin-password'),
    controller: _password,
    enabled: !_busy,
    obscureText: true,
    autocorrect: false,
    enableSuggestions: false,
    autofillHints: [
      create ? AutofillHints.newPassword : AutofillHints.password,
    ],
    onChanged: (_) => setState(() {}),
    decoration: const InputDecoration(
      labelText: 'Password',
      border: OutlineInputBorder(),
    ),
  );

  static const _gap = SizedBox(height: 16);

  List<Widget> _formChildren() => switch (_form) {
    SignInStart.create => _createForm(),
    SignInStart.signIn => _signInForm(),
    SignInStart.code => _codeForm(),
  };

  List<Widget> _createForm() {
    final known = _known;
    final closed = known?.signup == 'closed';
    final email = _email.text.trim();
    // The terms of who sells sync ask for it; whoever runs their own server
    // decides for themselves. Asked until the server is known not to sell it.
    final askAge = known?.billing ?? true;
    final canSubmit =
        !_busy &&
        !closed &&
        (_ofAge || !askAge) &&
        email.isNotEmpty &&
        longEnough(_password.text) &&
        _repeated.text == _password.text;
    return [
      _serverField,
      if (closed)
        Padding(
          padding: const EdgeInsets.only(top: 8),
          child: Text(
            "This server doesn't take new accounts.",
            style: TextStyle(color: Theme.of(context).colorScheme.error),
          ),
        ),
      _gap,
      _emailField,
      _gap,
      _passwordField(true),
      const SizedBox(height: 8),
      StrengthMeter(password: _password.text, email: _email.text),
      _gap,
      RepeatPassword(
        password: _password.text,
        controller: _repeated,
        enabled: !_busy,
        onChanged: () => setState(() {}),
      ),
      if (known?.signup == 'invite') ...[
        _gap,
        TextField(
          key: const ValueKey('signin-invite'),
          controller: _invite,
          enabled: !_busy,
          autocorrect: false,
          enableSuggestions: false,
          decoration: const InputDecoration(
            labelText: 'Invite code',
            border: OutlineInputBorder(),
          ),
        ),
      ],
      if (askAge)
        CheckboxListTile(
          key: const ValueKey('signin-of-age'),
          value: _ofAge,
          onChanged: _busy ? null : (v) => setState(() => _ofAge = v ?? false),
          title: const Text("I'm 16 or older."),
          controlAffinity: ListTileControlAffinity.leading,
          contentPadding: EdgeInsets.zero,
        ),
      ..._feedback('Creating your account…'),
      _buttons(
        FilledButton(
          key: const ValueKey('signin-submit'),
          onPressed: canSubmit
              ? () {
                  final server = _server.text;
                  final password = _password.text;
                  final invite = _invite.text.trim();
                  _run(
                    (s) => s.signup(
                      server,
                      email,
                      password,
                      invite.isEmpty ? null : invite,
                    ),
                  );
                }
              : null,
          child: const Text('Create account'),
        ),
      ),
    ];
  }

  List<Widget> _secondForm() {
    void submit() {
      final (server, email) = (_server.text, _email.text.trim());
      final (password, code) = (_password.text, _secondCode.text);
      _run((s) => s.login(server, email, password, code));
    }

    final canSubmit = !_busy && _secondCode.text.trim().isNotEmpty;
    return [
      const Text(
        'Enter the code from your authenticator app, or a recovery code.',
      ),
      _gap,
      // Passkeys work on the web only.
      const Text(
        'Only have a passkey? Go back and choose “Set up with a code”. '
        'A signed-in device shows the code under Set up another device.',
      ),
      _gap,
      TextField(
        key: const ValueKey('second-step-code'),
        controller: _secondCode,
        enabled: !_busy,
        autofocus: true,
        autocorrect: false,
        enableSuggestions: false,
        autofillHints: const [AutofillHints.oneTimeCode],
        decoration: const InputDecoration(
          labelText: 'Code',
          border: OutlineInputBorder(),
        ),
        onChanged: (_) => setState(() {}),
        onSubmitted: (_) {
          if (canSubmit) submit();
        },
      ),
      ..._feedback('Signing in…'),
      _buttons(
        FilledButton(
          key: const ValueKey('signin-submit'),
          onPressed: canSubmit ? submit : null,
          child: const Text('Sign in'),
        ),
      ),
    ];
  }

  List<Widget> _signInForm() {
    if (_second) return _secondForm();
    final email = _email.text.trim();
    final canSubmit = !_busy && email.isNotEmpty && _password.text.isNotEmpty;
    return [
      _serverField,
      _gap,
      _emailField,
      _gap,
      _passwordField(false),
      if (_known?.smtp ?? false)
        Align(
          alignment: Alignment.centerLeft,
          child: _forgot == _Forgot.sent
              ? Padding(
                  padding: const EdgeInsets.only(top: 12),
                  child: Semantics(
                    liveRegion: true,
                    child: const Text(
                      'If that address has an account, we sent it a link.',
                    ),
                  ),
                )
              : TextButton(
                  onPressed:
                      _busy || _forgot == _Forgot.sending || email.isEmpty
                      ? null
                      : _forgotPassword,
                  child: const Text('Forgot password?'),
                ),
        ),
      ..._feedback('Signing in…'),
      _buttons(
        FilledButton(
          key: const ValueKey('signin-submit'),
          onPressed: canSubmit
              ? () {
                  final server = _server.text;
                  final password = _password.text;
                  _run((s) => s.login(server, email, password));
                }
              : null,
          child: const Text('Sign in'),
        ),
      ),
    ];
  }

  List<Widget> _codeForm() => [
    CodeEntry(
      controller: _code,
      enabled: !_busy,
      onChanged: (_) => setState(() {}),
      onScanned: (code) => _run((s) => s.redeemCode(code)),
    ),
    ..._feedback('Setting up this device…'),
    _buttons(
      FilledButton(
        key: const ValueKey('signin-submit'),
        onPressed: !_busy && _code.text.trim().isNotEmpty
            ? () {
                final code = _code.text;
                _run((s) => s.redeemCode(code));
              }
            : null,
        child: const Text('Continue'),
      ),
    ),
  ];

  // ---- the steps ----

  List<Widget> _stepChildren(SignInStep step) => switch (step) {
    NumberStep(:final number) => [
      _NumberStep(number: number, onPoll: _wait),
      _buttons(const SizedBox.shrink(), back: 'Cancel'),
    ],
    LinkedStep() => _feedback('Setting up this device…'),
    KeyStep(:final rotated) => [
      _KeyStep(
        rotated: rotated,
        busy: _busy,
        feedback: _feedback('Checking your key…'),
        buttons: _buttons,
        onSubmit: (key) => _run((s) => s.key(key)),
      ),
    ],
    OtherAccountStep(:final other, :final email) => [
      Text(
        'This device has tasks from another account',
        style: Theme.of(context).textTheme.titleMedium,
      ),
      const SizedBox(height: 8),
      Text(
        'The tasks on this device last synced with '
        '${other ?? 'another account'}. What should happen to them before '
        'you sign in to $email?',
      ),
      ..._feedback('Signing in…'),
      Padding(
        padding: const EdgeInsets.only(top: 16),
        child: Wrap(
          alignment: WrapAlignment.end,
          spacing: 8,
          runSpacing: 8,
          children: [
            TextButton(
              onPressed: _canBack ? _back : null,
              child: const Text('Cancel'),
            ),
            TextButton(
              onPressed: _busy ? null : () => _removeLocal(email),
              child: const Text('Remove them from this device'),
            ),
            FilledButton(
              onPressed: _busy
                  ? null
                  : () => _run((s) => s.continueWith(SignInChoice.addLocal)),
              child: Text('Add them to $email'),
            ),
          ],
        ),
      ),
    ],
    WordsStep(:final words) => [
      _WordsStep(
        words: words,
        busy: _busy,
        feedback: _feedback('Setting up…'),
        buttons: _buttons,
        onSubmit: () => _run((s) => s.continueWith(SignInChoice.wordsSaved)),
      ),
    ],
    QuestionStep(:final rejoin, :final recommendRejoin) => [
      _QuestionStep(
        key: ValueKey('question-$rejoin-$recommendRejoin'),
        rejoin: rejoin,
        recommendRejoin: recommendRejoin,
        busy: _busy,
        feedback: _feedback,
        buttons: _buttons,
        onChoose: (mode) =>
            _run((s) => s.continueWith(SignInChoice.join(mode))),
      ),
    ],
    UnconfirmedStep() => [
      const Text(
        'Confirm your email to start syncing. Your tasks are safe on this '
        'device.',
      ),
      Padding(
        padding: const EdgeInsets.only(top: 16),
        child: Align(
          alignment: Alignment.centerRight,
          child: FilledButton(
            onPressed: () => widget.onDone(0),
            child: const Text('Continue'),
          ),
        ),
      ),
    ],
    // Never waited at: the flow lands these elsewhere.
    DoneStep() => const [],
  };
}

enum _Forgot { idle, sending, sent }

typedef _Buttons = Widget Function(Widget primary, {String back});

class _KeyStep extends StatefulWidget {
  const _KeyStep({
    required this.rotated,
    required this.busy,
    required this.feedback,
    required this.buttons,
    required this.onSubmit,
  });

  final bool rotated;
  final bool busy;
  final List<Widget> feedback;
  final _Buttons buttons;
  final ValueChanged<String> onSubmit;

  @override
  State<_KeyStep> createState() => _KeyStepState();
}

class _KeyStepState extends State<_KeyStep> {
  final _key = TextEditingController();
  bool _shown = false;

  @override
  void dispose() {
    _key.dispose();
    super.dispose();
  }

  /// Pastes the clipboard at the selection with each run of whitespace as one
  /// space, so a key written one word per line stays words.
  Future<void> _pasteKey() async {
    final data = await Clipboard.getData(Clipboard.kTextPlain);
    if (!mounted) return;
    final text = data?.text?.trim().replaceAll(RegExp(r'\s+'), ' ');
    if (text == null || text.isEmpty) return;
    final v = _key.value;
    final sel = v.selection.isValid
        ? v.selection
        : TextSelection.collapsed(offset: v.text.length);
    final next = v.text.replaceRange(sel.start, sel.end, text);
    setState(() {
      _key.value = TextEditingValue(
        text: next,
        selection: TextSelection.collapsed(offset: sel.start + text.length),
      );
    });
  }

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (widget.rotated) ...[
          const Text(replacedElsewhereText),
          const SizedBox(height: 12),
        ],
        const Text(
          'Enter your encryption key: the 24 words, or the 43-character key.',
        ),
        const SizedBox(height: 16),
        TextField(
          key: const ValueKey('key-field'),
          controller: _key,
          enabled: !widget.busy,
          autofocus: true,
          obscureText: !_shown,
          // An obscured field is single-line, and Flutter drops newlines from
          // what is pasted into one (its single-line formatter runs before any
          // of ours), which would glue words pasted one per line. Paste from
          // the menu turns them into spaces instead.
          contextMenuBuilder: (context, editable) =>
              AdaptiveTextSelectionToolbar.buttonItems(
                anchors: editable.contextMenuAnchors,
                buttonItems: [
                  for (final item in editable.contextMenuButtonItems)
                    if (item.type == ContextMenuButtonType.paste)
                      ContextMenuButtonItem(
                        type: item.type,
                        onPressed: () {
                          editable.hideToolbar();
                          _pasteKey();
                        },
                      )
                    else
                      item,
                ],
              ),
          keyboardType: secretFieldKeyboard,
          autocorrect: false,
          enableSuggestions: false,
          textCapitalization: TextCapitalization.none,
          onChanged: (_) => setState(() {}),
          style: const TextStyle(fontFamily: 'monospace', fontSize: 13),
          decoration: InputDecoration(
            labelText: 'Encryption key',
            border: const OutlineInputBorder(),
            suffixIcon: IconButton(
              tooltip: _shown ? 'Hide key' : 'Show key',
              icon: Icon(_shown ? Icons.visibility_off : Icons.visibility),
              onPressed: () => setState(() => _shown = !_shown),
            ),
          ),
        ),
        ...widget.feedback,
        widget.buttons(
          FilledButton(
            onPressed: widget.busy || _key.text.trim().isEmpty
                ? null
                : () => widget.onSubmit(_key.text),
            child: const Text('Continue'),
          ),
          back: 'Cancel',
        ),
      ],
    );
  }
}

class _WordsStep extends StatefulWidget {
  const _WordsStep({
    required this.words,
    required this.busy,
    required this.feedback,
    required this.buttons,
    required this.onSubmit,
  });

  final String words;
  final bool busy;
  final List<Widget> feedback;
  final _Buttons buttons;
  final VoidCallback onSubmit;

  @override
  State<_WordsStep> createState() => _WordsStepState();
}

class _WordsStepState extends State<_WordsStep> {
  bool _saved = false;
  bool _copied = false;
  Timer? _copiedTimer;

  @override
  void dispose() {
    _copiedTimer?.cancel();
    super.dispose();
  }

  Future<void> _copy() async {
    try {
      await copySecret(widget.words);
    } on Object {
      return; // the words can still be written down
    }
    if (!mounted) return;
    setState(() => _copied = true);
    _copiedTimer?.cancel();
    _copiedTimer = Timer(const Duration(seconds: 2), () {
      if (mounted) setState(() => _copied = false);
    });
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const Text('Your encryption key, as 24 words:'),
        const SizedBox(height: 12),
        WordsGrid(words: widget.words),
        Align(
          alignment: Alignment.centerLeft,
          child: TextButton.icon(
            onPressed: _copy,
            icon: const Icon(Icons.copy),
            label: Text(_copied ? 'Copied' : 'Copy'),
          ),
        ),
        Container(
          padding: const EdgeInsets.all(12),
          decoration: BoxDecoration(
            color: scheme.tertiaryContainer,
            borderRadius: BorderRadius.circular(8),
          ),
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Icon(
                Icons.warning_amber_rounded,
                color: scheme.onTertiaryContainer,
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Text(
                  saveWordsText,
                  style: TextStyle(color: scheme.onTertiaryContainer),
                ),
              ),
            ],
          ),
        ),
        const SizedBox(height: 8),
        CheckboxListTile(
          value: _saved,
          onChanged: widget.busy
              ? null
              : (v) => setState(() => _saved = v ?? false),
          title: const Text("I've saved them"),
          controlAffinity: ListTileControlAffinity.leading,
          contentPadding: EdgeInsets.zero,
        ),
        ...widget.feedback,
        widget.buttons(
          FilledButton(
            onPressed: !_saved || widget.busy ? null : widget.onSubmit,
            child: const Text('Continue'),
          ),
          back: 'Cancel',
        ),
      ],
    );
  }
}

class _QuestionStep extends StatefulWidget {
  const _QuestionStep({
    super.key,
    required this.rejoin,
    required this.recommendRejoin,
    required this.busy,
    required this.feedback,
    required this.buttons,
    required this.onChoose,
  });

  final bool rejoin;
  final bool recommendRejoin;
  final bool busy;
  final List<Widget> Function(String busyText) feedback;
  final _Buttons buttons;
  final ValueChanged<JoinModeDto> onChoose;

  @override
  State<_QuestionStep> createState() => _QuestionStepState();
}

class _QuestionStepState extends State<_QuestionStep> {
  late JoinModeDto _choice = widget.rejoin && widget.recommendRejoin
      ? JoinModeDto.rejoin
      : JoinModeDto.merge;

  List<JoinOption> get _options => [
    if (widget.rejoin)
      JoinOption(
        rejoinOption.mode,
        widget.recommendRejoin
            ? '${rejoinOption.label} (recommended)'
            : rejoinOption.label,
        rejoinOption.help,
      ),
    ...joinOptions,
  ];

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(
          'This account already has tasks. What should happen to the tasks '
          'on this device?',
          style: Theme.of(context).textTheme.titleMedium,
        ),
        const SizedBox(height: 8),
        RadioGroup<JoinModeDto>(
          groupValue: _choice,
          onChanged: (v) {
            if (widget.busy || v == null) return;
            setState(() => _choice = v);
          },
          child: Column(
            children: [
              for (final o in _options)
                RadioListTile<JoinModeDto>(
                  contentPadding: EdgeInsets.zero,
                  value: o.mode,
                  enabled: !widget.busy,
                  title: Text(o.label),
                  subtitle: Text(o.help),
                ),
            ],
          ),
        ),
        ...widget.feedback(
          'Downloading your tasks… This can take a few seconds for a large '
          'account.',
        ),
        widget.buttons(
          FilledButton(
            onPressed: widget.busy ? null : () => widget.onChoose(_choice),
            child: const Text('Continue'),
          ),
          back: 'Cancel',
        ),
      ],
    );
  }
}

/// A step that is running: a spinner and [text]. A new device's first
/// download can take long with many tasks, so after [patience] it says that
/// it is still at work.
class BusyStatus extends StatefulWidget {
  const BusyStatus(this.text, {super.key});

  final String text;

  static const patience = Duration(seconds: 4);

  @override
  State<BusyStatus> createState() => _BusyStatusState();
}

class _BusyStatusState extends State<BusyStatus> {
  bool _long = false;
  late final Timer _timer;

  @override
  void initState() {
    super.initState();
    _timer = Timer(BusyStatus.patience, () => setState(() => _long = true));
  }

  @override
  void dispose() {
    _timer.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(top: 12),
    child: Row(
      children: [
        const SizedBox.square(
          dimension: 18,
          child: CircularProgressIndicator(strokeWidth: 2),
        ),
        const SizedBox(width: 12),
        Expanded(
          child: Semantics(
            liveRegion: true,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(widget.text),
                if (_long)
                  const Text(
                    'Still working. With many tasks this can take a minute.',
                  ),
              ],
            ),
          ),
        ),
      ],
    ),
  );
}

/// The number to choose on the other device, until it was.
class _NumberStep extends StatefulWidget {
  const _NumberStep({required this.number, required this.onPoll});

  final int number;
  final Future<void> Function() onPoll;

  @override
  State<_NumberStep> createState() => _NumberStepState();
}

class _NumberStepState extends State<_NumberStep> {
  Timer? _timer;

  @override
  void initState() {
    super.initState();
    _again();
  }

  void _again() => _timer = Timer(linkPollEvery, () async {
    await widget.onPoll();
    if (mounted) _again();
  });

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const Text('Choose this number on your other device.'),
        const SizedBox(height: 16),
        Text(
          '${widget.number}',
          key: const ValueKey('link-number'),
          textAlign: TextAlign.center,
          style: theme.textTheme.displayLarge,
        ),
        const SizedBox(height: 16),
        Text(
          'Waiting for your other device…',
          style: theme.textTheme.bodyMedium?.copyWith(
            color: theme.colorScheme.onSurfaceVariant,
          ),
        ),
      ],
    );
  }
}
