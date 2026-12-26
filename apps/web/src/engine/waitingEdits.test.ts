import { describe, expect, it, vi } from "vitest";
import type { Command } from "../core/generated/Command";
import { createSettings, memoryKv } from "./settings";
import { createWaitingEdits } from "./waitingEdits";

const add = (title: string): Command => ({ AddTask: { list: "MyTasks", parent: null, title, details: "", when: null, deadline: null, starred: false, repeat: null } });
const complete = (id: string): Command => ({ Complete: { id } });
const flush = () => new Promise((r) => setTimeout(r));

/** An engine that answers when `release` is called (at once while not held). */
function setup(kv = memoryKv(), fail: (what: string) => string | null = () => null) {
  const ran: string[] = [];
  let held = false;
  let waiting: (() => void)[] = [];
  let n = 0;
  const engine = async (what: string) => {
    ran.push(what);
    if (held) await new Promise<void>((r) => waiting.push(r));
    const kind = fail(what);
    if (kind !== null) throw new Error(JSON.stringify({ kind, message: "no" }));
    return what;
  };
  const edits = createWaitingEdits({
    settings: createSettings(kv),
    exec: (c) => engine(JSON.stringify(c)),
    addTaskAs: (id, t) => engine(`${id} ${t.title}`),
    busy: () => held,
    newId: () => `id${++n}`,
  });
  return {
    kv,
    ran,
    edits,
    hold: () => (held = true),
    release: () => {
      held = false;
      waiting.forEach((r) => r());
      waiting = [];
    },
  };
}

describe("waiting edits", () => {
  it("runs what another engine left, but not while its own wait", async () => {
    const s = setup();
    await s.kv.put("waitingEdits", [{ command: complete("x") }]);
    await s.edits.takeOver();
    expect(s.ran).toEqual([JSON.stringify(complete("x"))]);
    expect(s.kv.data.has("waitingEdits")).toBe(false);

    s.hold();
    const own = s.edits.run(complete("y"));
    await flush();
    await s.edits.takeOver();
    expect(s.ran).toHaveLength(2);
    s.release();
    await own;
  });

  it("stores nothing while the engine is free", async () => {
    const s = setup();
    const put = vi.spyOn(s.kv, "put");
    await s.edits.run(add("a"));
    expect(put).not.toHaveBeenCalled();
  });

  it("stores an edit that waits, until it has run", async () => {
    const s = setup();
    s.hold();
    const a = s.edits.run(add("a"));
    const b = s.edits.run(complete("x"));
    await flush();
    expect(s.kv.data.get("waitingEdits")).toEqual([{ command: add("a"), taskId: "id1" }, { command: complete("x") }]);
    s.release();
    expect(await a).toBe("id1 a");
    await b;
    await flush();
    expect(s.kv.data.has("waitingEdits")).toBe(false);
  });

  it("an add keeps the id its page gave it", async () => {
    const s = setup();
    expect(await s.edits.run(add("a"), "page")).toBe("page a");
    s.hold();
    void s.edits.run(add("b"), "page2");
    await flush();
    expect(s.kv.data.get("waitingEdits")).toEqual([{ command: add("b"), taskId: "page2" }]);
  });

  it("the next start runs what was left, in order and with the same task id", async () => {
    const first = setup();
    first.hold();
    void first.edits.run(add("a"));
    void first.edits.run(complete("x"));
    await flush();
    const next = setup(memoryKv({ waitingEdits: structuredClone(first.kv.data.get("waitingEdits")) as never }));
    await next.edits.replay();
    expect(next.ran).toEqual(["id1 a", JSON.stringify(complete("x"))]);
    expect(next.kv.data.has("waitingEdits")).toBe(false);
  });

  it("an undo isn't stored, and stays behind the edit before it", async () => {
    const s = setup();
    s.hold();
    void s.edits.run(add("a"));
    void s.edits.run("Undo");
    await flush();
    expect(s.kv.data.get("waitingEdits")).toHaveLength(1);
    expect(s.ran).toEqual(["id1 a", '"Undo"']);
  });

  it("a refused edit rejects and isn't kept", async () => {
    const s = setup(memoryKv(), () => "not_found");
    s.hold();
    const a = s.edits.run(complete("x"));
    a.catch(() => undefined);
    await flush();
    s.release();
    await expect(a).rejects.toThrow("not_found");
    await flush();
    expect(s.kv.data.has("waitingEdits")).toBe(false);
  });

  it("a replay drops an edit that no longer fits, and keeps the rest when storage fails", async () => {
    const left = [{ command: complete("gone") }, { command: complete("x") }, { command: complete("y") }];
    const s = setup(memoryKv({ waitingEdits: left }), (w) => (w.includes("gone") ? "not_found" : w.includes('"x"') ? "storage" : null));
    await s.edits.replay();
    await flush();
    expect(s.kv.data.get("waitingEdits")).toEqual(left.slice(1));
  });

  it("an edit still runs when it can't be stored", async () => {
    const s = setup();
    s.kv.put = () => Promise.reject(new Error("full"));
    s.hold();
    const a = s.edits.run(add("a"));
    await flush();
    s.release();
    expect(await a).toBe("id1 a");
  });
});
