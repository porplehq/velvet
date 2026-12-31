import { useEffect, useRef, useState } from "react";
import { Alert, Box, Button, CircularProgress, FormHelperText, TextField, Typography } from "@mui/material";
import { leaveHashRoute, type HashRoute } from "../app/hashRoute";
import { EngineError, type DeviceMode } from "../engine/rpc";
import { errorText } from "../lib/errorText";
import { OnboardingCard } from "../onboarding/Welcome";
import { useEngine } from "../state/EngineProvider";
import { BillingPage } from "../billing/BillingPage";
import { CancelPage, WaitingPage, WithdrawPage } from "../billing/WithoutSignIn";
import { SignInFlow } from "./SignInFlow";
import { RepeatPassword, StrengthMeter, longEnough } from "./StrengthMeter";

const INVALID = "This link is invalid or has expired.";

const failure = (e: unknown) => (e instanceof EngineError && e.code === "token_invalid" ? INVALID : errorText(e));

/**
 * The page an emailed link opens (`#/verify`, `#/reset`, `#/signup`), outside the board and the welcome screen.
 * `onLeave` runs once the hash is gone (the device's mode may have changed). A verify or reset page drops the hash
 * as soon as its token is used; the caller keeps showing it until `onLeave`.
 */
export function LinkPage({ route, mode, onLeave }: { route: HashRoute; mode: DeviceMode | undefined; onLeave(): void }) {
  const leave = () => {
    leaveHashRoute();
    onLeave();
  };
  switch (route.page) {
    case "verify":
      return <VerifyPage token={route.token} onLeave={leave} />;
    case "reset":
      return <ResetPage token={route.token} onLeave={leave} />;
    case "signup":
      return <SignupPage invite={route.invite} mode={mode} onLeave={leave} />;
    case "billing":
      return <BillingPage key={`${route.back}-${route.code}`} back={route.back} code={route.code} mode={mode} onLeave={leave} />;
    case "cancel":
      return <CancelPage key={`${route.done}-${route.token}`} token={route.token} done={route.done} onLeave={leave} />;
    case "waiting":
      return <WaitingPage key={route.token} token={route.token} onLeave={leave} />;
    case "withdraw":
      return <WithdrawPage onLeave={leave} />;
  }
}

function ContinueButton({ onClick }: { onClick(): void }) {
  return (
    <Box sx={{ display: "flex", justifyContent: "flex-end" }}>
      <Button variant="contained" autoFocus onClick={onClick}>
        Continue
      </Button>
    </Box>
  );
}

/** Confirms the address once, on opening; Continue asks for a sync (one waiting for the confirmation goes now). */
function VerifyPage({ token, onLeave }: { token: string; onLeave(): void }) {
  const engine = useEngine();
  const [result, setResult] = useState<{ ok: true } | { ok: false; message: string } | null>(null);
  const asked = useRef<string | null>(null);

  useEffect(() => {
    if (!engine || asked.current === token) return;
    asked.current = token;
    engine.call({ op: "verifyEmail", token }).then(
      () => {
        leaveHashRoute(); // used: a reload mustn't send it again (the page stays until Continue)
        setResult({ ok: true });
      },
      (e: unknown) => setResult({ ok: false, message: failure(e) }),
    );
  }, [engine, token]);

  const next = () => {
    engine?.call({ op: "sync" }).catch(() => {});
    onLeave();
  };

  return (
    <OnboardingCard title="Confirm your email">
      {result === null ? (
        <FormHelperText role="status" sx={{ mx: 0, display: "flex", alignItems: "center", gap: 1 }}>
          <CircularProgress size={14} aria-hidden="true" />
          Confirming your email…
        </FormHelperText>
      ) : result.ok ? (
        <Typography>Your email is confirmed.</Typography>
      ) : (
        <Alert severity="error">{result.message}</Alert>
      )}
      {result !== null && <ContinueButton onClick={next} />}
    </OnboardingCard>
  );
}

/** A new password for the account the link is for (every session is signed out by the server). */
function ResetPage({ token, onLeave }: { token: string; onLeave(): void }) {
  const engine = useEngine();
  const [password, setPassword] = useState("");
  const [repeated, setRepeated] = useState("");
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const submit = async () => {
    if (!engine) return;
    setBusy(true);
    setError(null);
    try {
      await engine.call({ op: "resetConfirm", token, password });
      leaveHashRoute(); // used: a reload mustn't send it again (the page stays until Continue)
      setDone(true);
    } catch (e) {
      setError(failure(e));
    } finally {
      setBusy(false);
    }
  };

  if (done) {
    return (
      <OnboardingCard title="Set a new password">
        <Typography>Your password is set. Sign in with it on each device.</Typography>
        <ContinueButton onClick={onLeave} />
      </OnboardingCard>
    );
  }
  return (
    <OnboardingCard title="Set a new password">
      <Box
        component="form"
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
        sx={{ display: "flex", flexDirection: "column", gap: 1.5 }}
      >
        <TextField label="New password" type="password" autoComplete="new-password" value={password} onChange={(e) => setPassword(e.target.value)} fullWidth size="small" autoFocus disabled={busy} />
        <StrengthMeter password={password} email="" />
        <RepeatPassword password={password} value={repeated} onChange={setRepeated} disabled={busy} />
        {error && <Alert severity="error">{error}</Alert>}
        <Box sx={{ display: "flex", gap: 1, justifyContent: "flex-end" }}>
          <Button onClick={onLeave} disabled={busy}>
            Cancel
          </Button>
          <Button type="submit" variant="contained" disabled={!engine || busy || !longEnough(password) || repeated !== password}>
            Set password
          </Button>
        </Box>
      </Box>
    </OnboardingCard>
  );
}

/** Create account with the link's invite; a device that is already set up only says so. */
function SignupPage({ invite, mode, onLeave }: { invite: string | null; mode: DeviceMode | undefined; onLeave(): void }) {
  // The mode on opening decides: signing up here changes it before the last step (the address to confirm).
  const [opened, setOpened] = useState(mode);
  if (opened === undefined && mode !== undefined) setOpened(mode);
  if (opened === undefined) return null;
  if (opened !== "welcome") {
    return (
      <OnboardingCard title="Welcome to Velvet">
        <Typography>This device is already set up.</Typography>
        <ContinueButton onClick={onLeave} />
      </OnboardingCard>
    );
  }
  return (
    <OnboardingCard title="Welcome to Velvet">
      <SignInFlow start="create" invite={invite} onDone={onLeave} onBack={onLeave} />
    </OnboardingCard>
  );
}
