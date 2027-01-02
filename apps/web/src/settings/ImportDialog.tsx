import { createContext, useRef, useState } from "react";
import { Alert, Box, Button, Checkbox, CircularProgress, Dialog, DialogActions, DialogContent, DialogTitle, FormControlLabel, List, ListItemButton, ListItemText, Typography } from "@mui/material";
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

/**
 * Microsoft To Do has no export file of its own, so it isn't offered until Velvet can sign in there and fetch the tasks. In dev and the
 * e2e build, `localStorage["velvet.importMicrosoft"]` shows it.
 */
const microsoftOffered = () => (import.meta.env.DEV || import.meta.env.VITE_E2E === "1") && localStorage.getItem("velvet.importMicrosoft") !== null;

type Step =
  | { at: "choose" }
  // `completed`: how many completed tasks the file has that aren't here, known from the first look at it.
  | { at: "microsoft"; data: string; summary: ImportSummary; completed: number; withCompleted: boolean }
  | { at: "taskwarrior"; json: string; preview: TwImportPreview }
  | { at: "googleDone"; report: ImportReport }
  | { at: "done"; added: number; summary: ImportSummary | null };

/** Reading a file changes nothing, so it can be left; an import can't. */
type Work = "reading" | "importing";

/** What a step says, focused when the step appears: the button that led to it is gone, and a screen reader reads it out. */
const focusOnMount = (el: HTMLElement | null) => el?.focus();
const said = { ref: focusOnMount, tabIndex: -1, role: "status", sx: { outline: "none", whiteSpace: "pre-line" } } as const;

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
export function ImportDialog({ open, onClose, onExited }: { open: boolean; onClose(): void; onExited(): void }) {
  const engine = useEngine();
  const hideUndo = useHideUndo();
  const [step, setStep] = useState<Step>({ at: "choose" });
  const [error, setError] = useState<string | null>(null);
  const [work, setWork] = useState<Work | null>(null);
  // Counts the work begun and the times the dialog was left: an answer to anything but the latest is dropped.
  const latest = useRef(0);

  // Opened again while it still fades out, it starts over too.
  const [wasOpen, setWasOpen] = useState(open);
  if (open !== wasOpen) {
    setWasOpen(open);
    if (open) {
      setStep({ at: "choose" });
      setError(null);
      setWork(null);
    }
  }

  /** `f` gives the step to show next, if any; `failed` is the step to go back to. */
  const run = async (kind: Work, f: () => Promise<Step | undefined>, failed?: Step) => {
    const mine = ++latest.current;
    setWork(kind);
    setError(null);
    let next: Step | undefined;
    let problem: string | null = null;
    try {
      next = await f();
    } catch (e) {
      next = failed;
      problem = errorText(e);
    }
    if (mine !== latest.current) return;
    if (next) setStep(next);
    setError(problem);
    setWork(null);
  };
  const exec = (command: Command) => engine!.call<CommandOutput>({ op: "exec", command });
  /** Runs a command that changes tasks. */
  const change = async (command: Command) => {
    hideUndo();
    const out = await exec(command);
    hideUndo(); // again: the command before this one may have answered, and shown its button, since
    return out;
  };

  const previewMicrosoft = async (data: string, withCompleted: boolean, completed?: number): Promise<Step | undefined> => {
    const out = await exec({ PreviewImport: { source: "MicrosoftToDo", data, options: { completed: withCompleted } } });
    if (typeof out === "object" && "Imported" in out)
      return { at: "microsoft", data, summary: out.Imported, completed: completed ?? out.Imported.completed_left_out, withCompleted };
  };

  const choose = (id: AppId, file: File) =>
    // Google Tasks has no preview: its file is imported at once.
    run(id === "google" ? "importing" : "reading", async () => {
      const json = await file.text();
      if (id === "microsoft") return previewMicrosoft(json, false);
      if (id === "taskwarrior") {
        const out = await exec({ PreviewTaskwarriorImport: { json } });
        if (typeof out === "object" && "TwPreview" in out) return { at: "taskwarrior", json, preview: out.TwPreview };
        return;
      }
      const out = await change({ ImportGoogle: { json } });
      if (typeof out === "object" && "Import" in out) return { at: "googleDone", report: out.Import };
    });

  const importNow = () =>
    run("importing", async () => {
      if (step.at === "microsoft") {
        const out = await change({ ImportTasks: { source: "MicrosoftToDo", data: step.data, options: { completed: step.withCompleted } } });
        if (typeof out === "object" && "Imported" in out) return { at: "done", added: out.Imported.tasks, summary: out.Imported };
      } else if (step.at === "taskwarrior") {
        const out = await change({ ImportTaskwarrior: { json: step.json } });
        if (typeof out === "object" && "TwPreview" in out) return { at: "done", added: out.TwPreview.new_tasks, summary: null };
      }
    });

  // Not while it imports: what it did is only said here.
  const close = () => {
    if (work === "importing") return;
    latest.current++;
    onClose();
  };
  const title = step.at === "microsoft" ? "Import from Microsoft To Do" : step.at === "taskwarrior" ? "Import from Taskwarrior" : "Import from another app";
  const asking = step.at === "microsoft" || step.at === "taskwarrior";
  const nothingNew = step.at === "microsoft" ? step.summary.tasks === 0 : step.at === "taskwarrior" && step.preview.new_tasks === 0;

  return (
    <Dialog open={open} onClose={close} fullWidth maxWidth="xs" aria-labelledby="import-title" slotProps={{ transition: { onExited } }}>
      <DialogTitle id="import-title">{title}</DialogTitle>
      <DialogContent sx={{ display: "flex", flexDirection: "column", gap: 1.5 }}>
        {step.at === "choose" && (
          <List component="div" disablePadding sx={{ mx: -2 }}>
            {APPS.filter((a) => a.id !== "microsoft" || microsoftOffered()).map((a) => (
              <AppRow key={a.id} name={a.name} file={a.file} disabled={!engine || work !== null} onFile={(f) => void choose(a.id, f)} />
            ))}
          </List>
        )}
        {step.at === "microsoft" && (
          <>
            <Typography data-testid="import-preview" {...said}>{summaryText(step.summary)}</Typography>
            {step.completed > 0 && (
              <FormControlLabel
                control={
                  <Checkbox
                    checked={step.withCompleted}
                    disabled={work === "importing"}
                    onChange={(e) => {
                      if (work !== null) return; // not disabled, which would lose the keyboard focus
                      const on = e.target.checked;
                      setStep({ ...step, withCompleted: on });
                      void run("reading", () => previewMicrosoft(step.data, on, step.completed), step);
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
            <Typography data-testid="tw-preview" {...said}>{twPreviewText(step.preview)}</Typography>
            {step.preview.unreadable.length > 0 && <Folded label="Unreadable" items={step.preview.unreadable} />}
          </>
        )}
        {step.at === "googleDone" && (
          <Typography data-testid="import-report" variant="body2" {...said}>
            {reportText(step.report)}
          </Typography>
        )}
        {step.at === "done" && (
          <>
            <Typography data-testid="import-added" {...said}>
              {addedText(step.added)}
            </Typography>
            {step.summary && <Notes summary={step.summary} />}
          </>
        )}
        {error && <Alert severity="error">{error}</Alert>}
      </DialogContent>
      <DialogActions>
        <Box role="status" sx={{ flex: 1, pl: 2, display: "flex", alignItems: "center", gap: 1 }}>
          {work && (
            <>
              <CircularProgress size={14} aria-hidden="true" />
              <Typography variant="body2">{work === "reading" ? "Reading the file…" : "Importing…"}</Typography>
            </>
          )}
        </Box>
        <Button onClick={close} disabled={work === "importing"}>
          {asking || step.at === "choose" ? "Cancel" : "Close"}
        </Button>
        {asking && (
          <Button onClick={() => void importNow()} disabled={work !== null || nothingNew}>
            Import
          </Button>
        )}
      </DialogActions>
    </Dialog>
  );
}
