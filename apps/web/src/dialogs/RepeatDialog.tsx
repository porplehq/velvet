import { useState } from "react";
import {
  Box,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  FormControlLabel,
  MenuItem,
  Radio,
  RadioGroup,
  TextField,
  ToggleButton,
  ToggleButtonGroup,
  Typography,
} from "@mui/material";
import type { Freq } from "../core/generated/Freq";
import type { RepeatRule } from "../core/generated/RepeatRule";
import type { When } from "../core/generated/When";
import { todayYmd, weekdayOf } from "../lib/dateLabels";
import { partsToWhen, whenToParts } from "../lib/whenParts";
import type { Clock } from "../lib/clock";
import type { Weekday } from "../core/generated/Weekday";
import { WEEKDAY_CODES, WEEKDAY_NAMES, defaultForm, formToRule, monthDayOf, nthLabel, ruleToForm, type RepeatForm } from "../lib/repeat";
import { DateField } from "./DateField";
import { TimeField } from "./TimeField";
import { errorText } from "../lib/errorText";

type Props = {
  open: boolean;
  /** The rule being edited; null starts from the defaults. */
  rule: RepeatRule | null;
  /** The task's date; its day is the start and its time (if any) is "Set time". */
  when: When | null;
  now: Date;
  tz: string;
  /**
   * Receives the rule and the (possibly changed) date of the task. The caller closes the dialog on success; an error
   * message (returned or as a rejection) is shown inside the dialog, which stays open.
   */
  onDone(rule: RepeatRule, when: When): void | string | Promise<void | string>;
  /** When given and a rule exists, offers a button that removes the repeat. */
  onRemove?(): void;
  onClose(): void;
  /** After the dialog has finished closing (the caller can then move focus). */
  onClosed?(): void;
};

const UNITS: [Freq, string][] = [
  ["Daily", "day"],
  ["Weekly", "week"],
  ["Monthly", "month"],
  ["Yearly", "year"],
];

export function RepeatDialog(props: Props) {
  // Remount the body per open so it starts from the current values.
  return (
    <Dialog open={props.open} onClose={props.onClose} maxWidth="xs" fullWidth slotProps={{ transition: { onExited: props.onClosed } }}>
      <Body {...props} />
    </Dialog>
  );
}

const numberValue = (n: number) => (Number.isNaN(n) ? "" : n);

function Body({ rule, when, now, tz, onDone, onRemove, onClose }: Props) {
  const start0 = whenToParts(when, now, tz);
  const [startsYmd, setStarts] = useState(start0.ymd);
  const [time, setTime] = useState<Clock | null>(start0.time);
  const [form, setForm] = useState<RepeatForm>(() => (rule ? ruleToForm(rule, start0.ymd) : defaultForm(start0.ymd)));
  const set = (p: Partial<RepeatForm>) => setForm((f) => ({ ...f, ...p }));
  const thisYear = Number(todayYmd(now, tz).slice(0, 4));
  const today = todayYmd(now, tz);

  const valid = Number.isInteger(form.interval) && form.interval >= 1 && (form.endKind !== "after" || (Number.isInteger(form.endAfter) && form.endAfter >= 1));

  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const done = async () => {
    setError(null);
    setBusy(true);
    try {
      const failed = await onDone(formToRule(form, startsYmd), partsToWhen({ ymd: startsYmd, time }, tz));
      if (typeof failed === "string") setError(failed);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  const changeFreq = (freq: Freq) => set({ freq, weekdays: freq === "Weekly" && form.weekdays.length === 0 ? [WEEKDAY_CODES[weekdayOf(startsYmd)]] : form.weekdays });

  return (
    <>
      <DialogContent data-testid="repeat-dialog" sx={{ display: "flex", flexDirection: "column", gap: 2, pt: 3 }}>
        <Box sx={{ display: "flex", alignItems: "center", gap: 1, flexWrap: "wrap" }}>
          <Typography component="span" sx={{ fontSize: 14 }}>
            Repeats every
          </Typography>
          <TextField
            type="number"
            size="small"
            value={numberValue(form.interval)}
            onChange={(e) => set({ interval: e.target.value === "" ? NaN : Number(e.target.value) })}
            slotProps={{ htmlInput: { min: 1, "aria-label": "Repeat interval" } }}
            sx={{ width: 80 }}
          />
          <TextField select size="small" value={form.freq} onChange={(e) => changeFreq(e.target.value as Freq)} slotProps={{ htmlInput: { "aria-label": "Repeat unit" }, select: { SelectDisplayProps: { "aria-label": "Repeat unit" } } }} sx={{ minWidth: 110 }}>
            {UNITS.map(([f, u]) => (
              <MenuItem key={f} value={f}>
                {form.interval === 1 ? u : `${u}s`}
              </MenuItem>
            ))}
          </TextField>
        </Box>

        {form.freq === "Weekly" && (
          <ToggleButtonGroup
            size="small"
            value={form.weekdays}
            onChange={(_e, v: Weekday[]) => set({ weekdays: v })}
            aria-label="Repeat on"
            sx={{ flexWrap: "wrap" }}
          >
            {WEEKDAY_CODES.map((code, i) => (
              <ToggleButton key={code} value={code} aria-label={WEEKDAY_NAMES[i]} sx={{ width: 36, borderRadius: "50% !important" }}>
                {WEEKDAY_NAMES[i][0]}
              </ToggleButton>
            ))}
          </ToggleButtonGroup>
        )}

        {form.freq === "Monthly" && (
          <TextField select size="small" value={form.monthlyKind} onChange={(e) => set({ monthlyKind: e.target.value as RepeatForm["monthlyKind"] })} slotProps={{ select: { SelectDisplayProps: { "aria-label": "Monthly repeat by" } } }}>
            <MenuItem value="day">Monthly on day {monthDayOf(form, startsYmd)}</MenuItem>
            <MenuItem value="nth">Monthly on {nthLabel(startsYmd)}</MenuItem>
          </TextField>
        )}

        <Box sx={{ display: "flex", alignItems: "center", gap: 1 }}>
          <Typography component="span" sx={{ fontSize: 14, width: 56 }}>
            Set time
          </Typography>
          <TimeField value={time} onChange={setTime} label="Set time" placeholder="Set time" clearable />
        </Box>

        <Box sx={{ display: "flex", alignItems: "center", gap: 1 }}>
          <Typography component="span" sx={{ fontSize: 14, width: 56 }}>
            Starts
          </Typography>
          <DateField label="Starts" value={startsYmd} onChange={setStarts} thisYear={thisYear} todayYmd={today} />
        </Box>

        <Box>
          <Typography sx={{ fontSize: 14, mb: 0.5 }}>Ends</Typography>
          <RadioGroup value={form.endKind} onChange={(e) => set({ endKind: e.target.value as RepeatForm["endKind"] })} aria-label="Ends">
            <FormControlLabel value="never" control={<Radio size="small" />} label="Never" />
            <Box sx={{ display: "flex", alignItems: "center" }}>
              <FormControlLabel value="on" control={<Radio size="small" />} label="On" sx={{ mr: 1 }} />
              <DateField label="Ends on" value={form.endOn} onChange={(endOn) => set({ endOn, endKind: "on" })} thisYear={thisYear} todayYmd={today} />
            </Box>
            <Box sx={{ display: "flex", alignItems: "center", gap: 1 }}>
              <FormControlLabel value="after" control={<Radio size="small" />} label="After" sx={{ mr: 0 }} />
              <TextField
                type="number"
                size="small"
                value={numberValue(form.endAfter)}
                onChange={(e) => set({ endAfter: e.target.value === "" ? NaN : Number(e.target.value), endKind: "after" })}
                slotProps={{ htmlInput: { min: 1, "aria-label": "Occurrences" } }}
                sx={{ width: 80 }}
              />
              <Typography component="span" sx={{ fontSize: 14 }}>
                occurrences
              </Typography>
            </Box>
          </RadioGroup>
        </Box>
        {error && (
          <Typography role="alert" color="error" sx={{ fontSize: 13 }}>
            {error}
          </Typography>
        )}
      </DialogContent>
      <DialogActions>
        {rule && onRemove && (
          <Button onClick={onRemove} sx={{ mr: "auto" }}>
            Don&apos;t repeat
          </Button>
        )}
        <Button onClick={onClose}>Cancel</Button>
        <Button onClick={() => void done()} disabled={!valid || busy}>
          Done
        </Button>
      </DialogActions>
    </>
  );
}
