import { useState } from "react";
import { Box, Button, Dialog, DialogActions, DialogContent, DialogTitle, MenuItem, TextField, Typography } from "@mui/material";
import { usePrefs, type Prefs } from "../state/prefs";
import { ImportExport } from "./ImportExport";
import { useDeviceMode } from "../state/useDeviceMode";
import { SyncPanel, SyncedPanel } from "./SyncPanel";
import { AboutLinks } from "./AboutLinks";

const clock = (minutes: number): string => {
  const h = Math.floor(minutes / 60);
  return `${h % 12 || 12}:${String(minutes % 60).padStart(2, "0")} ${h < 12 ? "AM" : "PM"}`;
};

const OFF = "off";
const REMINDER_CHOICES = [6, 7, 8, 9, 10, 11, 12, 15, 18, 20].map((h) => h * 60);

function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <Box component="section" aria-label={title} sx={{ display: "flex", flexDirection: "column", gap: 1.5 }}>
      <Typography component="h3" variant="subtitle2" color="text.secondary">
        {title}
      </Typography>
      {children}
    </Box>
  );
}

/** `serverVersion`: the signed-in server's version; null when signed out or not known yet. */
export function SettingsDialog({ open, onClose, onImport, serverVersion }: { open: boolean; onClose(): void; onImport(): void; serverVersion: string | null }) {
  const { mode } = useDeviceMode();
  const [prefs, setPrefs] = usePrefs();
  // A sign-in started in the local panel keeps it up until the flow ends, even once the device has an account.
  const [signingIn, setSigningIn] = useState(false);
  const choices = prefs.reminderMinutes !== null && !REMINDER_CHOICES.includes(prefs.reminderMinutes) ? [...REMINDER_CHOICES, prefs.reminderMinutes].sort((a, b) => a - b) : REMINDER_CHOICES;

  return (
    <Dialog open={open} onClose={onClose} fullWidth maxWidth="sm" aria-labelledby="settings-title">
      <DialogTitle id="settings-title">Settings</DialogTitle>
      <DialogContent sx={{ display: "flex", flexDirection: "column", gap: 3 }}>
        <Section title="Sync">
          {mode === "local" || signingIn ? <SyncPanel onSigningIn={setSigningIn} /> : mode === "synced" ? <SyncedPanel /> : null}
        </Section>
        <Section title="This device">
          <TextField
            select
            variant="filled"
            label="Reminder time for date-only tasks"
            size="small"
            value={prefs.reminderMinutes === null ? OFF : String(prefs.reminderMinutes)}
            onChange={(e) => setPrefs({ reminderMinutes: e.target.value === OFF ? null : Number(e.target.value) })}
          >
            <MenuItem value={OFF}>Off</MenuItem>
            {choices.map((m) => (
              <MenuItem key={m} value={String(m)}>
                {clock(m)}
              </MenuItem>
            ))}
          </TextField>
          <TextField select variant="filled" label="Theme" size="small" value={prefs.theme} onChange={(e) => setPrefs({ theme: e.target.value as Prefs["theme"] })}>
            <MenuItem value="system">System</MenuItem>
            <MenuItem value="light">Light</MenuItem>
            <MenuItem value="dark">Dark</MenuItem>
          </TextField>
        </Section>
        <Section title="Data">
          <ImportExport onImport={onImport} />
        </Section>
        <Section title="About">
          <AboutLinks serverVersion={serverVersion} />
        </Section>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>Close</Button>
      </DialogActions>
    </Dialog>
  );
}
