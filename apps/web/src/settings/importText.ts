import type { ImportNoteKind } from "../core/generated/ImportNoteKind";
import type { ImportReport } from "../core/generated/ImportReport";
import type { ImportSummary } from "../core/generated/ImportSummary";
import type { TwImportPreview } from "../core/generated/TwImportPreview";

const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

export function reportText(r: ImportReport): string {
  const summary = `${plural(r.lists_created, "list")} created, ${plural(r.tasks_created, "task")} created, ${plural(r.tasks_updated, "task")} updated, ${r.skipped} skipped`;
  return r.repeats.length > 0
    ? `${summary}
Re-create these repeats by hand: ${r.repeats.join(", ")}`
    : summary;
}

export function twPreviewText(p: TwImportPreview): string {
  return `${p.new_tasks} new, ${p.already_present} already here, ${p.unreadable.length} unreadable`;
}

export const addedText = (n: number): string => `Added ${plural(n, "task")}`;

export function summaryText(s: ImportSummary): string {
  const here = s.already_present > 0 ? ` ${s.already_present} already here.` : "";
  return s.tasks > 0 ? `${plural(s.tasks, "task")} in ${plural(s.lists, "list")}.${here}` : `Nothing new.${here}`;
}

/** The same words as the command line's `print_import`. */
const NOTES: Record<ImportNoteKind, string> = {
  Repeat: "Repeats to set up by hand",
  Deadline: "Deadline left out, as the task repeats",
  Date: "Date can't be read",
  Reminder: "Reminder left out",
  StartDate: "Start date left out",
  Status: "Imported as open",
  SubtasksInDetails: "Subtasks put in the details, as the task repeats",
  NewSubtasks: "New subtasks left out, as the task repeats",
  Attachments: "Attachments left out",
  Links: "Links left out",
  Tags: "Tags left out",
  SharedLists: "Shared lists, copied",
  UnknownFields: "Unknown fields left out",
};
export const noteLabel = (kind: ImportNoteKind): string => NOTES[kind];
