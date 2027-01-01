// Cancelling, withdrawing and the waiting list for someone who can't, or doesn't want to, sign in.
import { type ReactNode, useEffect, useRef, useState } from "react";
import { Alert, Box, Button, CircularProgress, Link, TextField, Typography } from "@mui/material";
import { EngineError, type Me } from "../engine/rpc";
import { errorText } from "../lib/errorText";
import { OnboardingCard } from "../onboarding/Welcome";
import { useEngine } from "../state/EngineProvider";
import { usePlan } from "./Subscription";
import { CANCEL, NO_SALES, NO_STRIPE, WAITING, WITHDRAW, countryName, orEmail, withdrawText } from "./text";

function failure(e: unknown): string {
  switch (e instanceof EngineError ? e.code : undefined) {
    case "token_invalid":
      return CANCEL.invalid;
    case "already_open":
      return WAITING.open;
    case "mail_failed":
      return WITHDRAW.failed;
    case "bad_request":
      return WITHDRAW.name;
    case "billing_unavailable":
      return NO_STRIPE;
    case "not_found":
    case "http_404": // the billing routes are missing
      return NO_SALES;
    default:
      return errorText(e);
  }
}

const Buttons = ({ children }: { children: ReactNode }) => <Box sx={{ display: "flex", gap: 1, justifyContent: "flex-end" }}>{children}</Box>;

/** Runs one request at a time and keeps its error as text. */
function useAction() {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    // The browser kept this page while Stripe's was open.
    const back = (e: PageTransitionEvent) => {
      if (e.persisted) setBusy(false);
    };
    window.addEventListener("pageshow", back);
    return () => window.removeEventListener("pageshow", back);
  }, []);
  const run = async (f: () => Promise<void>, leaves = false) => {
    setBusy(true);
    setError(null);
    try {
      await f();
      if (!leaves) setBusy(false);
    } catch (e) {
      setError(failure(e));
      setBusy(false);
    }
  };
  return { busy, error, run };
}

/** `#/cancel`: emails a link. With its `token`: on to Stripe's page. `done`: back from there. */
export function CancelPage({ token, done, onLeave }: { token: string | null; done: boolean; onLeave(): void }) {
  const engine = useEngine();
  const { busy, error, run } = useAction();
  const [email, setEmail] = useState("");
  const [sent, setSent] = useState(false);
  if (done || sent) {
    return (
      <OnboardingCard title={CANCEL.title}>
        <Typography role="status">{done ? CANCEL.done : CANCEL.sent}</Typography>
        <Buttons>
          <Button onClick={onLeave}>Close</Button>
        </Buttons>
      </OnboardingCard>
    );
  }
  const submit = () =>
    token === null
      ? run(async () => {
          await engine!.call({ op: "billingCancelRequest", email });
          setSent(true);
        })
      : run(async () => location.assign(await engine!.call<string>({ op: "billingCancel", token })), true);
  return (
    <OnboardingCard title={CANCEL.title}>
      <Box
        component="form"
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
        sx={{ display: "flex", flexDirection: "column", gap: 1.5 }}
      >
        <Typography>{token === null ? CANCEL.ask : CANCEL.open}</Typography>
        {token === null && <TextField label="Email" type="email" autoComplete="email" value={email} onChange={(e) => setEmail(e.target.value)} fullWidth size="small" autoFocus disabled={busy} />}
        {error !== null && <Alert severity="error">{error}</Alert>}
        <Buttons>
          <Button onClick={onLeave} disabled={busy}>
            Not now
          </Button>
          <Button type="submit" variant="contained" disabled={!engine || busy || (token === null && email.trim() === "")}>
            {token === null ? "Send link" : CANCEL.title}
          </Button>
        </Buttons>
      </Box>
    </OnboardingCard>
  );
}

/** `#/waiting`: opening the emailed link confirms the address; opening it again is how to take it back. */
export function WaitingPage({ token, onLeave }: { token: string; onLeave(): void }) {
  const engine = useEngine();
  const { busy, error, run } = useAction();
  const [country, setCountry] = useState<string | null>(null);
  const [removed, setRemoved] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const asked = useRef(false);
  useEffect(() => {
    if (!engine || asked.current) return;
    asked.current = true;
    engine.call<string>({ op: "billingWaitConfirm", token }).then(setCountry, (e: unknown) => setFailed(failure(e)));
  }, [engine, token]);
  const remove = () =>
    run(async () => {
      await engine!.call({ op: "billingWaitRemove", token });
      setRemoved(true);
    });
  return (
    <OnboardingCard title={WAITING.title}>
      {removed ? (
        <Typography role="status">{WAITING.removed}</Typography>
      ) : failed !== null ? (
        <Alert severity="error">{failed}</Alert>
      ) : country === null ? (
        <CircularProgress size={20} aria-label="Loading" />
      ) : (
        <Typography role="status">{WAITING.done(countryName(country))}</Typography>
      )}
      {error !== null && <Alert severity="error">{error}</Alert>}
      <Buttons>
        {country !== null && !removed && (
          <Button onClick={() => void remove()} disabled={busy}>
            {WAITING.remove}
          </Button>
        )}
        <Button onClick={onLeave} disabled={busy}>
          Close
        </Button>
      </Buttons>
    </OnboardingCard>
  );
}

/** `#/withdraw`: name and address, then a second look. It counts once it is confirmed: no link to open first. */
export function WithdrawPage({ onLeave }: { onLeave(): void }) {
  const engine = useEngine();
  const { plan } = usePlan(null);
  const { busy, error, run } = useAction();
  const [name, setName] = useState("");
  // Null until typed in: this device's account until then.
  const [typed, setTyped] = useState<string | null>(null);
  const [own, setOwn] = useState("");
  const [step, setStep] = useState<"form" | "check" | "sent">("form");
  const email = typed ?? own;
  useEffect(() => {
    engine?.call<Me | null>({ op: "billingMe", session: null }).then(
      (me) => setOwn(me?.email ?? ""),
      () => {},
    );
  }, [engine]);
  if (step === "sent") {
    return (
      <OnboardingCard title={WITHDRAW.title}>
        <Typography role="status">{WITHDRAW.sent}</Typography>
        <Buttons>
          <Button onClick={onLeave}>Close</Button>
        </Buttons>
      </OnboardingCard>
    );
  }
  const submit = () => {
    if (step === "form") return setStep("check");
    void run(async () => {
      await engine!.call({ op: "billingWithdraw", name, email });
      setStep("sent");
    });
  };
  return (
    <OnboardingCard title={WITHDRAW.title}>
      <Box
        component="form"
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          submit();
        }}
        sx={{ display: "flex", flexDirection: "column", gap: 1.5 }}
      >
        {step === "form" ? (
          <>
            <Typography>{withdrawText(plan)}</Typography>
            {plan?.refund_policy && (
              <Link href={plan.refund_policy} target="_blank" rel="noopener" variant="body2">
                Refund policy
              </Link>
            )}
            <TextField label="Name" autoComplete="name" value={name} onChange={(e) => setName(e.target.value)} fullWidth size="small" autoFocus />
            <TextField label="Email of your account" type="email" autoComplete="email" value={email} onChange={(e) => setTyped(e.target.value)} fullWidth size="small" />
          </>
        ) : (
          <>
            <Typography sx={{ fontWeight: "bold" }}>{WITHDRAW.check}</Typography>
            <Typography sx={{ overflowWrap: "anywhere" }}>
              {name.trim()}
              <br />
              {email.trim()}
            </Typography>
          </>
        )}
        {error !== null && (
          <Alert severity="error">
            {error}
            {orEmail(plan)}
          </Alert>
        )}
        <Buttons>
          <Button onClick={step === "form" ? onLeave : () => setStep("form")} disabled={busy}>
            {step === "form" ? "Not now" : "Back"}
          </Button>
          <Button type="submit" variant="contained" disabled={!engine || busy || name.trim() === "" || email.trim() === ""}>
            {step === "form" ? "Continue" : WITHDRAW.confirm}
          </Button>
        </Buttons>
      </Box>
    </OnboardingCard>
  );
}
