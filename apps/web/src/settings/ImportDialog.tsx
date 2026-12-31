import { createContext, useRef, useState } from "react";
import { Alert, Box, Button, Checkbox, Dialog, DialogActions, DialogContent, DialogTitle, FormControlLabel, List, ListItemButton, ListItemText, Typography } from "@mui/material";
import type { Command } from "../core/generated/Command";
import type { CommandOutput } from "../core/generated/CommandOutput";
import type { ImportReport } from "../core/generated/ImportReport";
import type { ImportSummary } from "../core/generated/ImportSummary";
import type { TwImportPreview } from "../core/generated/TwImportPreview";
import { useEngine } from "../state/EngineProvider";
import { useHideUndo } from "../tasks/Snackbar";
import { errorText } from "../lib/errorText";
import { addedText, noteLabel, reportText, summaryText, twPreviewText } from "./importText";

/** Opens the import dialog; null where it isn't offered. */
export const OpenImportContext = createContext<(() => void) | null>(null);

type AppId = "google" | "microsoft" | "taskwarrior";

const APPS: { id: AppId; name: string; file: string }[] = [
  { id: "google", name: "Google Tasks", file: "Tasks.json from Google Takeout" },
  { id: "microsoft", name: "Microsoft To Do", file: "JSON from Microsoft Graph" },
  { id: "taskwarrior", name: "Taskwarrior", file: "JSON from task export" },
];

type Step =
  | { at: "choose" }
  // `completed`: how many completed tasks the file has that aren't here, known from the first look at it.
  | { at: "microsoft"; data: string; summary: ImportSummary; completed: number; withCompleted: boolean }
  | { at: "taskwarrior"; json: string; preview: TwImportPreview }
  | { at: "googleDone"; report: ImportReport }
  | { at: "done"; added: number; summary: ImportSummary | null };

/** More names than this are folded away. */
const NAMES_SHOWN = 5;

function Folded({ label, items }: { label: string; items: string[] }) {
  return (
    <details>
      <summary>{label}</summary>
      {items.map((s, i) => (
        <Typography key={i} variant="body2">
          {s}
        </Typography>
      ))}
    </details>
  );
}

/** What doesn't come along as it was. */
function Notes({ summary }: { summary: ImportSummary }) {
  if (summary.notes.length === 0) return null;
  return (
    <Box data-testid="import-notes" sx={{ display: "flex", flexDirection: "column", gap: 1, overflowWrap: "anywhere" }}>
      {summary.notes.map((n) =>
        n.items.length > NAMES_SHOWN ? (
          <Folded key={n.kind} label={`${noteLabel(n.kind)} (${n.items.length})`} items={n.items} />
        ) : (
          <Typography key={n.kind} variant="body2">
            {noteLabel(n.kind)}: {n.items.join(", ")}
          </Typography>
        ),
      )}
    </Box>
  );
}

function AppRow({ name, file, disabled, onFile }: { name: string; file: string; disabled: boolean; onFile(f: File): void }) {
  const input = useRef<HTMLInputElement>(null);
  return (
    <>
      <ListItemButton component="button" disabled={disabled} onClick={() => input.current?.click()} sx={{ width: "100%", textAlign: "left" }}>
        <ListItemText primary={name} secondary={file} />
      </ListItemButton>
      <input
        ref={input}
        type="file"
        hidden
        accept=".json,application/json"
        aria-label={`${name} export file`}
        onChange={(e) => {
          const chosen = e.target.files?.[0];
          e.target.value = ""; // the same file can be chosen again
          if (chosen) onFile(chosen);
        }}
      />
    </>
  );
}

/** Import from another app: pick the app and its file, see what will come over, import. */
export function ImportDialog({ open, onClose }: { open: boolean; onClose(): void }) {
  const engine = useEngine();
  const hideUndo = useHideUndo();
  const [step, setStep] = useState<Step>({ at: "choose" });
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const run = async (f: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    try {
      await f();
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  const exec = (command: Command) => engine!.call<CommandOutput>({ op: "exec", command });
  /** Runs a command that changes tasks. */
  const change = async (command: Command) => {
    hideUndo();
    const out = await exec(command);
    hideUndo(); // again: the command before this one may have answered, and shown its button, since
    return out;
  };

  const previewMicrosoft = async (data: string, withCompleted: boolean, completed?: number) => {
    const out = await exec({ PreviewImport: { source: "MicrosoftToDo", data, options: { completed: withCompleted } } });
    if (typeof out === "object" && "Imported" in out)
      setStep({ at: "microsoft", data, summary: out.Imported, completed: completed ?? out.Imported.completed_left_out, withCompleted });
  };

  const choose = (id: AppId, file: File) =>
    run(async () => {
      const json = await file.text();
      if (id === "microsoft") return previewMicrosoft(json, false);
      if (id === "taskwarrior") {
        const out = await exec({ PreviewTaskwarriorImport: { json } });
        if (typeof out === "object" && "TwPreview" in out) setStep({ at: "taskwarrior", json, preview: out.TwPreview });
        return;
      }
      const out = await change({ ImportGoogle: { json } });
      if (typeof out === "object" && "Import" in out) setStep({ at: "googleDone", report: out.Import });
    });

  const importNow = () =>
    run(async () => {
      if (step.at === "microsoft") {
        const out = await change({ ImportTasks: { source: "MicrosoftToDo", data: step.data, options: { completed: step.withCompleted } } });
        if (typeof out === "object" && "Imported" in out) setStep({ at: "done", added: out.Imported.tasks, summary: out.Imported });
      } else if (step.at === "taskwarrior") {
        const out = await change({ ImportTaskwarrior: { json: step.json } });
        if (typeof out === "object" && "TwPreview" in out) setStep({ at: "done", added: out.TwPreview.new_tasks, summary: null });
      }
    });

  // Not while it works: what it did is only said here.
  const close = () => {
    if (!busy) onClose();
  };
  const reset = () => {
    setStep({ at: "choose" });
    setError(null);
  };
  const title = step.at === "microsoft" ? "Import from Microsoft To Do" : step.at === "taskwarrior" ? "Import from Taskwarrior" : "Import from another app";
  const asking = step.at === "microsoft" || step.at === "taskwarrior";
  const nothingNew = step.at === "microsoft" ? step.summary.tasks === 0 : step.at === "taskwarrior" && step.preview.new_tasks === 0;

  return (
    <Dialog open={open} onClose={close} fullWidth maxWidth="xs" aria-labelledby="import-title" slotProps={{ transition: { onExited: reset } }}>
      <DialogTitle id="import-title">{title}</DialogTitle>
      <DialogContent sx={{ display: "flex", flexDirection: "column", gap: 1.5 }}>
        {step.at === "choose" && (
          <List disablePadding sx={{ mx: -2 }}>
            {APPS.map((a) => (
              <AppRow key={a.id} name={a.name} file={a.file} disabled={!engine || busy} onFile={(f) => void choose(a.id, f)} />
            ))}
          </List>
        )}
        {step.at === "microsoft" && (
          <>
            <Typography data-testid="import-preview">{summaryText(step.summary)}</Typography>
            {step.completed > 0 && (
              <FormControlLabel
                control={
                  <Checkbox
                    checked={step.withCompleted}
                    disabled={busy}
                    onChange={(e) => {
                      const on = e.target.checked;
                      setStep({ ...step, withCompleted: on });
                      void run(async () => {
                        try {
                          await previewMicrosoft(step.data, on, step.completed);
                        } catch (err) {
                          setStep(step);
                          throw err;
                        }
                      });
                    }}
                  />
                }
                label={`Completed tasks too (${step.completed})`}
              />
            )}
            <Notes summary={step.summary} />
          </>
        )}
        {step.at === "taskwarrior" && (
          <>
            <Typography data-testid="tw-preview">{twPreviewText(step.preview)}</Typography>
            {step.preview.unreadable.length > 0 && <Folded label="Unreadable" items={step.preview.unreadable} />}
          </>
        )}
        {step.at === "googleDone" && (
          <Typography data-testid="import-report" role="status" variant="body2" sx={{ whiteSpace: "pre-line" }}>
            {reportText(step.report)}
          </Typography>
        )}
        {step.at === "done" && (
          <>
            <Typography data-testid="import-added" role="status">
              {addedText(step.added)}
            </Typography>
            {step.summary && <Notes summary={step.summary} />}
          </>
        )}
        {error && <Alert severity="error">{error}</Alert>}
      </DialogContent>
      <DialogActions>
        <Button onClick={close} disabled={busy}>
          {asking || step.at === "choose" ? "Cancel" : "Close"}
        </Button>
        {asking && (
          <Button onClick={() => void importNow()} disabled={busy || nothingNew}>
            Import
          </Button>
        )}
      </DialogActions>
    </Dialog>
  );
}
