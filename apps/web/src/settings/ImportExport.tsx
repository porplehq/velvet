import { useState } from "react";
import { Alert, Box, Button, Typography } from "@mui/material";
import type { CommandOutput } from "../core/generated/CommandOutput";
import { localTz, todayYmd } from "../lib/dateLabels";
import type { EngineClient } from "../engine/client";
import { useEngine } from "../state/EngineProvider";
import { errorText } from "../lib/errorText";

/** Downloads every list and task as JSON: the Velvet backup (`velvet-export-<date>.json`) or Taskwarrior JSON (`velvet-taskwarrior-<date>.json`). */
export async function downloadExport(engine: EngineClient, kind: "backup" | "taskwarrior" = "backup"): Promise<void> {
  const out = await engine.call<CommandOutput>({ op: "exec", command: kind === "backup" ? "ExportJson" : "ExportTaskwarrior" });
  if (typeof out !== "object" || !("Export" in out)) throw new Error("Export failed");
  const url = URL.createObjectURL(new Blob([out.Export], { type: "application/json" }));
  const a = document.createElement("a");
  a.href = url;
  a.download = `velvet-${kind === "backup" ? "export" : "taskwarrior"}-${todayYmd(new Date(), localTz())}.json`;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

/** An Export button on its own, for the places that offer an export before something is lost. */
export function ExportButton() {
  const engine = useEngine();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const run = async () => {
    if (!engine) return;
    setBusy(true);
    setError(null);
    try {
      await downloadExport(engine);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Box sx={{ display: "flex", flexDirection: "column", gap: 1, alignItems: "flex-start" }}>
      <Button variant="outlined" onClick={() => void run()} disabled={!engine || busy}>
        Export
      </Button>
      {error && <Alert severity="error">{error}</Alert>}
    </Box>
  );
}

/** Import from another app, and export everything as JSON. */
export function ImportExport({ onImport }: { onImport(): void }) {
  const engine = useEngine();
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const exportAll = async (kind: "backup" | "taskwarrior") => {
    setBusy(true);
    setError(null);
    try {
      await downloadExport(engine!, kind);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Box sx={{ display: "flex", flexDirection: "column", gap: 1.5 }}>
      <Button variant="outlined" onClick={onImport} disabled={!engine} sx={{ alignSelf: "flex-start" }}>
        Import from another app
      </Button>
      <Box sx={{ display: "flex", gap: 1, flexWrap: "wrap", alignItems: "center" }}>
        <Typography variant="body2">Export</Typography>
        <Button variant="outlined" onClick={() => void exportAll("backup")} disabled={!engine || busy}>
          Velvet backup
        </Button>
        <Button variant="outlined" onClick={() => void exportAll("taskwarrior")} disabled={!engine || busy}>
          Taskwarrior JSON
        </Button>
      </Box>
      {error && <Alert severity="error">{error}</Alert>}
    </Box>
  );
}
