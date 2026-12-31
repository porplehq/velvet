// Edits that wait for a sync. The engine runs one thing at a time and a sync includes the network, so an edit made
// meanwhile waits in memory, where closing the page would lose it. Such an edit is also stored until it has run, and
// the next start runs what is left.
import type { Command } from "../core/generated/Command";
import type { NewTask } from "../core/generated/NewTask";
import { toErrorBody } from "./rpc";
import type { Settings } from "./settings";

/** `taskId`: the id an AddTask gives its task, so that running it twice adds one task. */
export type WaitingEdit = { command: Command; taskId?: string };

export interface EditDeps {
  settings: Pick<Settings, "get" | "put" | "del">;
  exec(command: Command): Promise<unknown>;
  addTaskAs(id: string, task: NewTask): Promise<unknown>;
  /** Whether something holds the engine, so an edit would wait. */
  busy(): boolean;
  newId(): string;
}

/**
 * Not stored: what changes nothing, imports (a dialog waits for them), and Undo. The page can close between an edit
 * running and its stored copy going, so a stored edit may run twice: a second Undo would undo something else.
 */
const NOT_STORED = new Set([
  "Undo",
  "ExportJson",
  "ExportTaskwarrior",
  "PreviewTaskwarriorImport",
  "ImportTaskwarrior",
  "ImportGoogle",
  "PreviewImport",
  "ImportTasks",
]);
const stored = (c: Command) => !NOT_STORED.has(typeof c === "string" ? c : Object.keys(c)[0]!);

export function createWaitingEdits(d: EditDeps) {
  let waiting: WaitingEdit[] = [];
  // Edits reach the engine in the order they came, whether they are stored first or not.
  let order: Promise<unknown> = Promise.resolve();
  let saves: Promise<void> = Promise.resolve();

  function save(): Promise<void> {
    saves = saves
      .then(() => (waiting.length > 0 ? d.settings.put("waitingEdits", waiting) : d.settings.del("waitingEdits")))
      .catch((e: unknown) => console.error("velvet worker: couldn't store the waiting edits", e));
    return saves;
  }

  const apply = ({ command, taskId }: WaitingEdit) =>
    taskId !== undefined && typeof command === "object" && "AddTask" in command ? d.addTaskAs(taskId, command.AddTask) : d.exec(command);

  const done = (edit: WaitingEdit) => {
    waiting = waiting.filter((e) => e !== edit);
    void save();
  };

  const edits = {
    async run(command: Command, taskId?: string): Promise<unknown> {
      const turn = order.then(async () => {
        const edit: WaitingEdit = { command, ...(taskId !== undefined && { taskId }) };
        const keep = stored(command) && (d.busy() || waiting.length > 0);
        if (keep) {
          if (typeof command === "object" && "AddTask" in command) edit.taskId ??= d.newId();
          waiting.push(edit);
          await save();
        }
        // In an object: the next edit's turn comes once this one is sent, not once it has run.
        return { edit, keep, result: apply(edit) };
      });
      order = turn.catch(() => undefined);
      const { edit, keep, result } = await turn;
      try {
        return await result;
      } finally {
        if (keep) done(edit);
      }
    },

    /** Runs what the last session left. An edit that no longer fits (its task is gone) is dropped. */
    async replay(): Promise<void> {
      waiting = (await d.settings.get("waitingEdits")) ?? [];
      for (const edit of [...waiting]) {
        try {
          await apply(edit);
        } catch (e) {
          const { kind } = toErrorBody(e);
          console.error("velvet worker: an edit from the last session failed", kind);
          // Not the edit's fault: it and the ones after it stay for the next start.
          if (kind === "storage" || kind === "update_required") return;
        }
        done(edit);
      }
      await saves;
    },

    /** Runs what another engine left when it ended. Not while edits of this one wait: they are what is stored then. */
    async takeOver(): Promise<void> {
      if (waiting.length === 0) await edits.replay();
    },
  };
  return edits;
}
