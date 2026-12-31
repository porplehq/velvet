import { useState } from "react";
import { Alert, Box, Button, Checkbox, FormControl, FormControlLabel, InputLabel, Link, MenuItem, Select, TextField, Typography } from "@mui/material";
import type { Plan } from "../core/generated/Plan";
import { errorText } from "../lib/errorText";
import { useEngine } from "../state/EngineProvider";
import { NOT_THERE, type Offer, SELF_HOST, WAITING, WHERE, countryName, otherCountries } from "./text";

export const NotThere = () => (
  <>
    {NOT_THERE}
    <Link href={SELF_HOST} target="_blank" rel="noopener">
      self-host Velvet
    </Link>
    .
  </>
);

/** Asks for an email once it opens in `country`. It sits inside other forms, so it can't be one. */
function TellMe({ country, disabled }: { country: string; disabled: boolean }) {
  const engine = useEngine();
  const [email, setEmail] = useState("");
  const [state, setState] = useState<"ask" | "busy" | "sent">("ask");
  const [error, setError] = useState<string | null>(null);
  if (state === "sent") return <Typography role="status">{WAITING.sent}</Typography>;
  const ready = engine !== null && !disabled && state === "ask" && email.trim() !== "";
  const send = async () => {
    if (!ready) return;
    setState("busy");
    setError(null);
    try {
      await engine.call({ op: "billingWait", email, country });
      setState("sent");
    } catch (e) {
      setError(errorText(e));
      setState("ask");
    }
  };
  return (
    <Box sx={{ display: "flex", flexDirection: "column", gap: 1 }}>
      <Box sx={{ display: "flex", flexWrap: "wrap", gap: 1 }}>
        <TextField
          label="Email"
          type="email"
          autoComplete="email"
          value={email}
          onChange={(e) => setEmail(e.target.value)}
          onKeyDown={(e) => {
            if (e.key !== "Enter") return;
            e.preventDefault(); // the form around it
            void send();
          }}
          size="small"
          sx={{ flex: "1 1 200px" }}
          disabled={disabled || state === "busy"}
        />
        <Button variant="outlined" onClick={() => void send()} disabled={!ready}>
          {WAITING.title}
        </Button>
      </Box>
      {error !== null && <Alert severity="error">{error}</Alert>}
    </Box>
  );
}

/** Whether it is sold in `country` ("": not chosen yet). */
export const isSold = (plan: Plan, country: string) => plan.countries === null || plan.countries.includes(country);

/** Where the person lives, if the plan lists countries: those first, then every other one. */
export function Country({ plan, value, onChange, disabled = false }: { plan: Plan; value: string; onChange(country: string): void; disabled?: boolean }) {
  if (plan.countries === null) return null;
  const sold = plan.countries;
  return (
    <>
      <FormControl size="small" fullWidth disabled={disabled}>
        <InputLabel id="billing-country">{WHERE}</InputLabel>
        <Select labelId="billing-country" label={WHERE} value={value} onChange={(e) => onChange(e.target.value)}>
          {[...sold, ...otherCountries(sold)].map((c, i) => (
            <MenuItem key={c} value={c} divider={i === sold.length - 1}>
              {countryName(c)}
            </MenuItem>
          ))}
        </Select>
      </FormControl>
      {!isSold(plan, value) && value !== "" && (
        <>
          <Alert severity="info">
            <NotThere />
          </Alert>
          <TellMe key={value} country={value} disabled={disabled} />
        </>
      )}
    </>
  );
}

/** The sentence they tick, with the terms and the refund policy. */
export function Agree({ offer, plan, checked, onChange, disabled = false }: { offer: Offer; plan: Plan; checked: boolean; onChange(checked: boolean): void; disabled?: boolean }) {
  const link = (text: string, href: string | null) =>
    href === null ? (
      text
    ) : (
      <Link href={href} target="_blank" rel="noopener">
        {text}
      </Link>
    );
  return (
    <FormControlLabel
      control={<Checkbox checked={checked} onChange={(e) => onChange(e.target.checked)} disabled={disabled} />}
      label={
        <>
          {offer.agree}
          {link("terms", plan.terms)} and {link("refund policy", plan.refund_policy)}.
        </>
      }
    />
  );
}
