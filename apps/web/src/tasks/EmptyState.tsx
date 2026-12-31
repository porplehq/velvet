import { useContext } from "react";
import { Box, Button, Typography } from "@mui/material";
import { OpenImportContext } from "../settings/ImportDialog";

export type EmptyKind = "empty" | "done" | "starred";

const COPY: Record<EmptyKind, { title: string; hint: string }> = {
  empty: { title: "No tasks yet", hint: "Tasks you add will show up here." },
  done: { title: "All tasks complete", hint: "Nice work!" },
  starred: { title: "No starred tasks", hint: "Star a task to keep it close at hand." },
};

/** Our own simple illustrations (no third-party artwork). */
function Art({ kind }: { kind: EmptyKind }) {
  const accent = "var(--velvet-accent, currentColor)";
  return (
    <svg width="120" height="96" viewBox="0 0 120 96" fill="none" aria-hidden="true" style={{ color: "inherit" }}>
      {kind === "empty" && (
        <g stroke={accent} strokeWidth="3" strokeLinecap="round" strokeLinejoin="round">
          <rect x="28" y="14" width="64" height="72" rx="8" />
          <path d="M44 14v-4h32v4" />
          <path d="M42 40h36M42 54h36M42 68h20" opacity="0.6" />
        </g>
      )}
      {kind === "done" && (
        <g stroke={accent} strokeWidth="3" strokeLinecap="round" strokeLinejoin="round">
          <circle cx="60" cy="48" r="34" />
          <path d="M44 48l12 12 22-24" />
        </g>
      )}
      {kind === "starred" && (
        <g stroke={accent} strokeWidth="3" strokeLinecap="round" strokeLinejoin="round">
          <path d="M60 12l13 26 29 4-21 20 5 29-26-14-26 14 5-29-21-20 29-4z" />
        </g>
      )}
    </svg>
  );
}

export function EmptyState({ kind }: { kind: EmptyKind }) {
  const { title, hint } = COPY[kind];
  const openImport = useContext(OpenImportContext);
  return (
    <Box data-testid="empty-state" sx={{ display: "flex", flexDirection: "column", alignItems: "center", textAlign: "center", color: "primary.main", px: 4, py: 5, gap: 1 }}>
      <Art kind={kind} />
      <Typography sx={{ color: "text.primary", fontSize: 16, mt: 1 }}>{title}</Typography>
      <Typography sx={{ color: "text.secondary", fontSize: 13 }}>{hint}</Typography>
      {kind === "empty" && openImport && <Button onClick={openImport}>Import from another app</Button>}
    </Box>
  );
}
