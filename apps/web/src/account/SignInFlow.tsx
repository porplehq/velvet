import { useEffect, useRef, useState } from "react";
import {
  Alert,
  Box,
  Button,
  Checkbox,
  CircularProgress,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  FormControl,
  FormControlLabel,
  FormHelperText,
  IconButton,
  InputAdornment,
  Radio,
  RadioGroup,
  TextField,
  Typography,
} from "@mui/material";
import { ConfirmDialog } from "../dialogs/ConfirmDialog";
import { BUSY_TEXT, EngineError, LINK_POLL_MS, type JoinMode, type RequestBody, type ServerInfo, type SignInStep } from "../engine/rpc";
import { changesReport } from "../engine/signin";
import { foreignKeyWarning, ownSyncUrl } from "../lib/server";
import { openBilling } from "../app/hashRoute";
import { Agree, Country, isSold } from "../billing/Terms";
import { ACTION, FREE, consentText, offerText } from "../billing/text";
import type { Plan } from "../core/generated/Plan";
import { useEngine } from "../state/EngineProvider";
import { useSnack } from "../tasks/Snackbar";
import { Icon } from "../app/Icon";
import { ExportButton } from "../settings/ImportExport";
import { CodeForm, needsCode } from "./CodeForm";
import { LINK } from "./devices";
import { ForgotPassword } from "./ForgotPassword";
import { RepeatPassword, StrengthMeter, longEnough } from "./StrengthMeter";
import { errorText } from "../lib/errorText";

export const OF_AGE = "I'm 16 or older.";
export const SAVE_WORDS = "Save these in your password manager. Without them, nobody can recover your tasks.";
const ROTATED = "This account now uses a different encryption key. A signed-in device shows it.";

/** How long a step runs (ms) before it says that it is still at work: a first download with many tasks takes a while. */
const PATIENCE = 4000;

function BusyStatus({ text }: { text: string }) {
  const [long, setLong] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setLong(true), PATIENCE);
    return () => clearTimeout(timer);
  }, []);
  return (
    <FormHelperText component="div" role="status" sx={{ mx: 0, display: "flex", alignItems: "center", gap: 1 }}>
      <CircularProgress size={14} aria-hidden="true" />
      <div>
        {text}
        {long && <div>Still working. With many tasks this can take a minute.</div>}
      </div>
    </FormHelperText>
  );
}

export const CHOICES: { mode: JoinMode; label: string; help: string }[] = [
  { mode: "Merge", label: "Merge", help: "Keep both. Lists with the same name are combined." },
  { mode: "KeepRemote", label: "Keep the server's tasks", help: "Remove this device's tasks and use the ones from the server." },
];

export const REJOIN = {
  mode: "Rejoin" as const,
  label: "Add this device's changes",
  help: "This device's changes since it last synced are added to the account's tasks. Use this when they're the same tasks under a new key.",
};

/**
 * A failed sign-in op as a sentence: "invalid key: …" becomes "That isn't a valid key (…).", a bad
 * setup code likewise; other invalid input reads as a sentence; anything else keeps its message.
 */
export function signInErrorText(e: unknown): string {
  if (e instanceof EngineError && e.code === "busy") return BUSY_TEXT;
  const m = e instanceof Error ? e.message : String(e);
  const key = /^invalid key: (.*)$/s.exec(m)?.[1];
  if (key !== undefined) return `That isn't a valid key (${key}).`;
  const code = /^invalid setup code: (.*)$/s.exec(m)?.[1];
  if (code !== undefined) return `That isn't a valid setup code (${code}).`;
  return errorText(e);
}

export type SignInStart = "signin" | "create" | "code";

type Props = {
  start: SignInStart;
  /** The server field's first value; `<origin>/sync` by default. */
  server?: string;
  email?: string;
  /** An invite code (from a signup link): the invite field shows, filled in. */
  invite?: string | null;
  /** From a free link: the new account syncs for free, also where nobody else can sign up. */
  free?: { code: string; plan: Plan } | null;
  /** The server can't be changed (signing in again to the account this device has). */
  fixedServer?: boolean;
  /** Signed in (or signed up, waiting for the address to be confirmed); `applied` as the `done` step's. */
  onDone(applied: number): void;
  onBack(): void;
};

/** A step the worker waits at (a sign-in session exists there). */
type Waiting = Exclude<SignInStep, { step: "done" } | { step: "unconfirmed" }>;

/**
 * Sign in, create an account, or set up with a code; then the steps the worker asks for (the key, the words, the
 * question), until it is done. Nothing is stored until the worker says `done` (or `unconfirmed`). Back or
 * Cancel once a session exists calls `signInCancel`, and so does leaving (unmount).
 */
export function SignInFlow({ start, server: initialServer, email: initialEmail, invite: initialInvite, free = null, fixedServer = false, onDone, onBack }: Props) {
  const engine = useEngine();
  const snack = useSnack();
  const [server, setServer] = useState(initialServer ?? ownSyncUrl(location.origin));
  const [email, setEmail] = useState(initialEmail ?? "");
  const [password, setPassword] = useState("");
  const [repeated, setRepeated] = useState("");
  const [country, setCountry] = useState("");
  const [agreed, setAgreed] = useState(false);
  const [ofAge, setOfAge] = useState(false);
  const [invite, setInvite] = useState(initialInvite ?? "");
  const [code, setCode] = useState("");
  const [info, setInfo] = useState<{ server: string; info: ServerInfo } | null>(null);
  const [step, setStep] = useState<Waiting | { step: "unconfirmed" } | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // The account has no subscription; this site has the page for it when it is this site's server.
  const [unsubscribed, setUnsubscribed] = useState(false);
  // The password was right; the account asks for a code too.
  const [second, setSecond] = useState(false);
  // Bumped by every op and by Back: an answer for an older one is dropped.
  const generation = useRef(0);
  // The worker holds a sign-in (a session) for this flow.
  const active = useRef(false);

  const cancelInWorker = () => {
    active.current = false;
    engine?.call({ op: "signInCancel" }).catch(() => {});
  };

  // Leaving with a sign-in in progress drops it.
  const engineRef = useRef(engine);
  useEffect(() => {
    engineRef.current = engine;
  }, [engine]);
  useEffect(
    () => () => {
      // An op still running is dropped too: run() cancels a session it makes.
      generation.current++;
      if (!active.current) return;
      active.current = false;
      engineRef.current?.call({ op: "signInCancel" }).catch(() => {});
    },
    [],
  );
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  // What the server offers (signup mode, SMTP): asked for the server in the field when it is settled.
  const [infoFor, setInfoFor] = useState(server);
  useEffect(() => {
    if (!engine || infoFor.trim() === "") return;
    let stale = false;
    engine.call<ServerInfo>({ op: "serverInfo", server: infoFor }).then(
      (i) => {
        if (!stale) setInfo({ server: infoFor, info: i });
      },
      () => {
        if (!stale) setInfo(null);
      },
    );
    return () => {
      stale = true;
    };
  }, [engine, infoFor]);
  const known = info !== null && info.server === server ? info.info : null;

  const land = (next: SignInStep) => {
    switch (next.step) {
      case "done":
        active.current = false;
        {
          const report = changesReport(next);
          if (report !== null) snack(report);
        }
        onDone(next.applied);
        return;
      case "unconfirmed":
        active.current = false;
        setStep(next);
        return;
      default:
        active.current = true;
        setStep(next);
    }
  };

  const run = async (body: RequestBody) => {
    if (!engine) return;
    const mine = ++generation.current;
    const at = step;
    setBusy(true);
    setError(null);
    setUnsubscribed(false);
    try {
      const next = await engine.call<SignInStep>(body);
      if (mine !== generation.current) {
        // Backed out while it ran: a session it made is dropped. One that finished first signed this device in: say
        // so (unless the flow is gone), rather than leave a form up.
        if (next.step === "done") {
          if (mounted.current) land(next);
        } else if (next.step !== "unconfirmed") engine.call({ op: "signInCancel" }).catch(() => {});
        return;
      }
      land(next);
    } catch (e) {
      if (mine !== generation.current) return;
      if (needsCode(e)) {
        setSecond(true);
        return;
      }
      setError(signInErrorText(e));
      // A mistyped or wrong key keeps the key step (and its session); any other failure ended the sign-in.
      const kind = e instanceof EngineError ? e.kind : null;
      setUnsubscribed(kind === "not_subscribed" && server === ownSyncUrl(location.origin));
      const stays = at?.step === "key" && (kind === "invalid_input" || kind === "wrong_key");
      if (!stays && at !== null) {
        active.current = false;
        setStep(null);
      }
    } finally {
      if (mine === generation.current) setBusy(false);
    }
  };

  /** At the `number` step: goes on once the other device agreed; an error ends it. */
  const wait = async () => {
    if (!engine) return;
    const mine = generation.current;
    try {
      const next = await engine.call<SignInStep>({ op: "signInWait" });
      if (mine !== generation.current || next.step !== "linked") return;
      setStep(next);
      void run({ op: "signInLinked" });
    } catch (e) {
      if (mine !== generation.current) return;
      active.current = false;
      setStep(null);
      setError(signInErrorText(e));
    }
  };

  /** Back: from a step to its form (the sign-in is dropped), from a form to whoever opened the flow. */
  const back = () => {
    generation.current++;
    setBusy(false);
    setError(null);
    if (active.current) cancelInWorker();
    if (step !== null && step.step !== "unconfirmed") {
      setStep(null);
      setSecond(false);
      return;
    }
    if (second) {
      setSecond(false);
      return;
    }
    onBack();
  };

  const status = (text: string) => busy && <BusyStatus text={text} />;
  const errorLine = error && (
    <Alert
      severity="error"
      action={
        unsubscribed && (
          <Button color="inherit" size="small" onClick={openBilling}>
            {ACTION.subscribe}
          </Button>
        )
      }
    >
      {error}
    </Alert>
  );
  // Back stays on while a form's op runs (a hung sign-in can be left), but not while a step's does: cancelling a join
  // midway can leave the server's tasks changed with this device not signed in, and a retried Merge would add them again.
  const buttons = (primary: React.ReactNode, backLabel = "Back") => (
    <Box sx={{ display: "flex", gap: 1, justifyContent: "flex-end", flexWrap: "wrap" }}>
      <Button onClick={back} disabled={busy && step !== null}>
        {backLabel}
      </Button>
      {primary}
    </Box>
  );

  if (step !== null) {
    switch (step.step) {
      case "number":
        return <NumberStep number={step.number} buttons={buttons} onPoll={wait} />;
      case "linked":
        return (
          <>
            {status("Setting up this device…")}
            {errorLine}
          </>
        );
      case "key":
        return <KeyStep rotated={step.rotated} busy={busy} status={status("Checking your key…")} error={errorLine} buttons={buttons} onSubmit={(key) => void run({ op: "signInKey", key })} />;
      case "words":
        return <WordsStep words={step.words} busy={busy} status={status("Setting up…")} error={errorLine} buttons={buttons} onSubmit={() => void run({ op: "signInContinue", choice: "words_saved" })} />;
      case "other_account":
        return (
          <OtherAccountStep
            other={step.other}
            email={step.email}
            busy={busy}
            status={status("Signing in…")}
            error={errorLine}
            onCancel={back}
            onChoose={(choice) => void run({ op: "signInContinue", choice })}
          />
        );
      case "question":
        return (
          <QuestionStep
            key={`${step.rejoin}-${step.recommendRejoin}`}
            rejoin={step.rejoin}
            recommendRejoin={step.recommendRejoin}
            busy={busy}
            status={status}
            error={errorLine}
            onCancel={back}
            onChoose={(mode) => void run({ op: "signInContinue", choice: mode })}
          />
        );
      case "unconfirmed":
        return (
          <>
            <Typography>Confirm your email to start syncing. Your tasks are safe on this device.</Typography>
            <Box sx={{ display: "flex", justifyContent: "flex-end" }}>
              <Button variant="contained" autoFocus onClick={() => onDone(0)}>
                Continue
              </Button>
            </Box>
          </>
        );
    }
  }

  const foreign = foreignKeyWarning(server, location.origin);
  const serverField = (
    <>
      <TextField
        label="Server"
        value={server}
        onChange={(e) => setServer(e.target.value)}
        onBlur={() => setInfoFor(server)}
        fullWidth
        size="small"
        disabled={busy}
        slotProps={{ input: { readOnly: fixedServer } }}
        spellCheck={false}
      />
      {foreign && <Alert severity="warning">{foreign}</Alert>}
    </>
  );
  const emailField = (
    <TextField
      label="Email"
      type="email"
      autoComplete="username"
      value={email}
      onChange={(e) => setEmail(e.target.value)}
      fullWidth
      size="small"
      disabled={busy}
      autoFocus={initialEmail === undefined}
    />
  );
  const passwordField = (autoComplete: string) => (
    <TextField
      label="Password"
      type="password"
      autoComplete={autoComplete}
      value={password}
      onChange={(e) => setPassword(e.target.value)}
      fullWidth
      size="small"
      disabled={busy}
      autoFocus={initialEmail !== undefined}
    />
  );

  if (start === "create") {
    const showInvite = known?.signup === "invite" || (initialInvite ?? null) !== null;
    const offer = free && offerText(free.plan, "month", "free", 0);
    const link = free && offer && { code: free.code, consent: consentText(offer), country: free.plan.countries === null ? null : country };
    const submit = () => void run({ op: "signup", server, email, password, invite: invite.trim() || null, free: link });
    // The terms of who sells sync ask for it; whoever runs their own server decides for themselves. Asked until the server is known not to sell it. Not sent or kept.
    const askAge = free !== null || known?.billing !== false;
    const ready = (!askAge || ofAge) && email.trim() !== "" && longEnough(password) && repeated === password && (free === null || (agreed && isSold(free.plan, country)));
    return (
      <Box component="form" noValidate onSubmit={(e) => {
          e.preventDefault();
          submit();
        }} sx={{ display: "flex", flexDirection: "column", gap: 1.5 }}>
        <Typography component="h2" variant="subtitle1">
          Create account
        </Typography>
        {free === null ? serverField : <Typography>{FREE}</Typography>}
        {emailField}
        {passwordField("new-password")}
        <StrengthMeter password={password} email={email} />
        <RepeatPassword password={password} value={repeated} onChange={setRepeated} disabled={busy} />
        {free && offer && (
          <>
            <Country plan={free.plan} value={country} onChange={setCountry} disabled={busy} />
            <Agree offer={offer} plan={free.plan} checked={agreed} onChange={setAgreed} disabled={busy} />
          </>
        )}
        {askAge && <FormControlLabel control={<Checkbox checked={ofAge} onChange={(e) => setOfAge(e.target.checked)} disabled={busy} />} label={OF_AGE} />}
        {showInvite && <TextField label="Invite code" value={invite} onChange={(e) => setInvite(e.target.value)} fullWidth size="small" disabled={busy} spellCheck={false} />}
        {status("Creating your account…")}
        {errorLine}
        {buttons(
          <Button type="submit" variant="contained" disabled={!engine || busy || !ready}>
            Create account
          </Button>,
          free === null ? "Back" : "Sign in instead",
        )}
      </Box>
    );
  }

  if (start === "signin" && second) {
    return <CodeForm server={server} email={email} password={password} busy={busy} status={status("Signing in…")} error={errorLine} onSubmit={(second) => void run({ op: "login", server, email, password, ...second })} onBack={back} />;
  }

  if (start === "signin") {
    const submit = () => void run({ op: "login", server, email, password });
    return (
      <Box component="form" noValidate onSubmit={(e) => {
          e.preventDefault();
          submit();
        }} sx={{ display: "flex", flexDirection: "column", gap: 1.5 }}>
        <Typography component="h2" variant="subtitle1">
          Sign in
        </Typography>
        {serverField}
        {emailField}
        {passwordField("current-password")}
        {known?.smtp && <ForgotPassword key={email} server={server} email={email} disabled={busy} onError={(e) => setError(e === null ? null : signInErrorText(e))} />}
        {status("Signing in…")}
        {errorLine}
        {buttons(
          <Button type="submit" variant="contained" disabled={!engine || busy || email.trim() === "" || password === ""}>
            Sign in
          </Button>,
        )}
      </Box>
    );
  }

  const submit = () => void run({ op: "redeemCode", code });
  return (
    <Box component="form" noValidate onSubmit={(e) => {
          e.preventDefault();
          submit();
        }} sx={{ display: "flex", flexDirection: "column", gap: 1.5 }}>
      <Typography component="h2" variant="subtitle1">
        Set up with a code
      </Typography>
      <Typography color="text.secondary" id="code-help">
        On your signed-in device, open Settings → Account and devices → Set up another device. Then paste the code here.
      </Typography>
      <TextField
        label="Code"
        value={code}
        onChange={(e) => setCode(e.target.value)}
        multiline
        minRows={2}
        fullWidth
        size="small"
        autoFocus
        disabled={busy}
        spellCheck={false}
        slotProps={{ htmlInput: { "aria-describedby": "code-help" }, input: { sx: { fontFamily: "monospace", fontSize: 12, overflowWrap: "anywhere" } } }}
      />
      {status("Setting up this device…")}
      {errorLine}
      {buttons(
        <Button type="submit" variant="contained" disabled={!engine || busy || code.trim() === ""}>
          Continue
        </Button>,
      )}
    </Box>
  );
}

/** The number to choose on the other device, until it was. */
function NumberStep({ number, buttons, onPoll }: { number: number; buttons(primary: React.ReactNode, back?: string): React.ReactNode; onPoll(): Promise<void> }) {
  const poll = useRef(onPoll);
  useEffect(() => {
    poll.current = onPoll;
  });
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout>;
    let gone = false;
    const again = () => {
      timer = setTimeout(() => void poll.current().finally(() => !gone && again()), LINK_POLL_MS);
    };
    again();
    return () => {
      gone = true;
      clearTimeout(timer);
    };
  }, []);
  return (
    <>
      <Typography>{LINK.number}</Typography>
      <Typography data-testid="link-number" sx={{ fontSize: 48, fontWeight: 600, textAlign: "center", fontVariantNumeric: "tabular-nums" }}>
        {number}
      </Typography>
      <Typography role="status" variant="body2" color="text.secondary">
        {LINK.waiting}
      </Typography>
      {buttons(null, "Cancel")}
    </>
  );
}

type StepProps = {
  busy: boolean;
  status: React.ReactNode;
  error: React.ReactNode;
  buttons(primary: React.ReactNode, backLabel?: string): React.ReactNode;
};

function KeyStep({ rotated, busy, status, error, buttons, onSubmit }: StepProps & { rotated: boolean; onSubmit(key: string): void }) {
  const [key, setKey] = useState("");
  const [shown, setShown] = useState(false);
  return (
    <Box component="form" noValidate onSubmit={(e) => {
        e.preventDefault();
        onSubmit(key);
      }} sx={{ display: "flex", flexDirection: "column", gap: 1.5 }}>
      {rotated && <Typography>{ROTATED}</Typography>}
      <Typography id="key-help">Enter your encryption key: the 24 words, or the 43-character key.</Typography>
      <TextField
        label="Encryption key"
        value={key}
        onChange={(e) => setKey(e.target.value)}
        onPaste={(e) => {
          // A single-line input drops newlines from a paste, gluing words written one per line.
          const text = e.clipboardData.getData("text");
          if (!/\s/.test(text.trim())) return;
          e.preventDefault();
          const el = e.target as HTMLInputElement;
          const [from, to] = [el.selectionStart ?? key.length, el.selectionEnd ?? key.length];
          const pasted = text.trim().replace(/\s+/g, " ");
          setKey(key.slice(0, from) + pasted + key.slice(to));
        }}
        type={shown ? "text" : "password"}
        fullWidth
        size="small"
        autoFocus
        disabled={busy}
        spellCheck={false}
        autoComplete="off"
        slotProps={{ htmlInput: { "aria-describedby": "key-help", autoCapitalize: "none" }, input: {
            sx: { fontFamily: "monospace", fontSize: 13 },
            endAdornment: (
              <InputAdornment position="end">
                <IconButton edge="end" size="small" aria-label={shown ? "Hide key" : "Show key"} onClick={() => setShown((v) => !v)}>
                  <Icon name={shown ? "visibility_off" : "visibility"} size={20} />
                </IconButton>
              </InputAdornment>
            ),
          },
        }}
      />
      {status}
      {error}
      {buttons(
        <Button type="submit" variant="contained" disabled={busy || key.trim() === ""}>
          Continue
        </Button>,
        "Cancel",
      )}
    </Box>
  );
}

/** A key's 24 words, numbered, in a grid (the list is named "Your 24 words"). */
export function WordsGrid({ words }: { words: string }) {
  return (
    <Box
      component="ol"
      role="list"
      aria-label="Your 24 words"
      sx={{ listStyle: "none", m: 0, p: 1.5, display: "grid", gridTemplateColumns: "repeat(4, 1fr)", gap: 1, border: 1, borderColor: "divider", borderRadius: 1 }}
    >
      {words.split(" ").map((w, i) => (
        <Box component="li" key={i} sx={{ fontFamily: "monospace", fontSize: 14, whiteSpace: "nowrap" }}>
          <Box component="span" sx={{ color: "text.secondary", display: "inline-block", minWidth: "2.5ch", textAlign: "right" }}>
            {`${i + 1}.`}
          </Box>{" "}
          {w}
        </Box>
      ))}
    </Box>
  );
}

function WordsStep({ words, busy, status, error, buttons, onSubmit }: StepProps & { words: string; onSubmit(): void }) {
  const [saved, setSaved] = useState(false);
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(words);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      // Clipboard blocked: the words can be selected.
    }
  };
  return (
    <>
      <Typography>Your encryption key, as 24 words:</Typography>
      <WordsGrid words={words} />
      <Box>
        <Button onClick={() => void copy()}>{copied ? "Copied" : "Copy"}</Button>
      </Box>
      <Alert severity="warning">{SAVE_WORDS}</Alert>
      <FormControlLabel control={<Checkbox checked={saved} onChange={(e) => setSaved(e.target.checked)} disabled={busy} />} label="I've saved them" />
      {status}
      {error}
      {buttons(
        <Button variant="contained" disabled={!saved || busy} onClick={onSubmit}>
          Continue
        </Button>,
        "Cancel",
      )}
    </>
  );
}

/** This device's tasks last synced with another account: add them to this one, remove them, or cancel. */
function OtherAccountStep({
  other,
  email,
  busy,
  status,
  error,
  onCancel,
  onChoose,
}: {
  other: string | null;
  email: string;
  busy: boolean;
  status: React.ReactNode;
  error: React.ReactNode;
  onCancel(): void;
  onChoose(choice: "add_local" | "remove_local"): void;
}) {
  const [removing, setRemoving] = useState(false);
  return (
    <>
      <Dialog open onClose={busy ? undefined : onCancel} maxWidth="xs" fullWidth aria-labelledby="other-account-title">
        <DialogTitle id="other-account-title">This device has tasks from another account</DialogTitle>
        <DialogContent>
          <Typography>{`The tasks on this device last synced with ${other ?? "another account"}. What should happen to them before you sign in to ${email}?`}</Typography>
          {status}
          {error}
        </DialogContent>
        <DialogActions sx={{ flexWrap: "wrap" }}>
          <Button onClick={onCancel} disabled={busy}>
            Cancel
          </Button>
          <Button disabled={busy} onClick={() => setRemoving(true)}>
            Remove them from this device
          </Button>
          <Button variant="contained" disabled={busy} onClick={() => onChoose("add_local")}>
            {`Add them to ${email}`}
          </Button>
        </DialogActions>
      </Dialog>
      <ConfirmDialog
        open={removing}
        title="Remove this device's tasks?"
        message={`This device's tasks are removed before you sign in to ${email}. Changes that never synced are lost. Export them first if you need them.`}
        confirmLabel="Remove tasks"
        destructive
        onConfirm={() => {
          setRemoving(false);
          onChoose("remove_local");
        }}
        onClose={() => setRemoving(false)}
      >
        <Box sx={{ mt: 2 }}>
          <ExportButton />
        </Box>
      </ConfirmDialog>
    </>
  );
}

function QuestionStep({
  rejoin,
  recommendRejoin,
  busy,
  status,
  error,
  onCancel,
  onChoose,
}: Omit<StepProps, "buttons" | "status"> & { status(text: string): React.ReactNode; rejoin: boolean; recommendRejoin: boolean; onCancel(): void; onChoose(mode: JoinMode): void }) {
  const choices = rejoin ? [{ ...REJOIN, label: recommendRejoin ? `${REJOIN.label} (recommended)` : REJOIN.label }, ...CHOICES] : CHOICES;
  const [choice, setChoice] = useState<JoinMode>(rejoin && recommendRejoin ? "Rejoin" : "Merge");
  return (
    <>
      <Typography>This account already has tasks.</Typography>
      <Dialog open onClose={busy ? undefined : onCancel} maxWidth="xs" fullWidth aria-labelledby="join-question-title">
        <DialogTitle id="join-question-title">This account already has tasks. What should happen to the tasks on this device?</DialogTitle>
        <DialogContent>
          <FormControl>
            <RadioGroup value={choice} onChange={(e) => setChoice(e.target.value as JoinMode)}>
              {choices.map((c) => (
                <FormControlLabel
                  key={c.mode}
                  value={c.mode}
                  disabled={busy}
                  sx={{ alignItems: "flex-start", mb: 1 }}
                  control={<Radio autoFocus={c.mode === choice} sx={{ pt: 0.5 }} />}
                  label={
                    <Box>
                      <Typography>{c.label}</Typography>
                      <Typography variant="body2" color="text.secondary">
                        {c.help}
                      </Typography>
                    </Box>
                  }
                />
              ))}
            </RadioGroup>
          </FormControl>
          {status("Downloading your tasks… This can take a few seconds for a large account.")}
          {error}
        </DialogContent>
        <DialogActions>
          <Button onClick={onCancel} disabled={busy}>
            Cancel
          </Button>
          <Button variant="contained" disabled={busy} onClick={() => onChoose(choice)}>
            Continue
          </Button>
        </DialogActions>
      </Dialog>
    </>
  );
}

