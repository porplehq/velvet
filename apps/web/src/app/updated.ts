// Two versions of the app open at once (a deploy while a tab is open) each run their own engine on the same tasks, and
// neither shows what the other changes until a reload. So pages tell each other their build, and one that isn't the
// build the server has now gives way: it reloads by itself while nobody looks at it, else it says so. The server
// decides, not a date or the order of loading: a server can also go back to an older version. What is typed in an open
// editor stays over a reload (../tasks/drafts.ts).
import { useEffect, useState } from "react";
import { useEngine } from "../state/EngineProvider";
import { saveEditors } from "../tasks/openEditors";

const CHANNEL = "velvet-build";
/** A tab hidden this long gives way: by then what was clicked before has reached the engine. */
const HIDDEN_MS = 5000;
/** This long after a page of another build went, its engine is gone too. */
const GONE_MS = 1000;
/** The builds this tab already reloaded for by itself. */
const RELOADED_KEY = "velvet.reloadedFor";

/** `hello` asks the others for a `reply`. */
type Message = { build: string; type: "hello" | "reply" | "bye" };

/** The build of the page `html`: its script, whose name changes with anything in the app. Null in development, or when it isn't Velvet. */
export const buildOf = (html: string): string | null => /<script[^>]*\ssrc="\/assets\/(index-[^"]+)"/.exec(html)?.[1] ?? null;

/** The build a page of build `mine` gives way to, given the build the server has (null: unknown); null: it stays. */
export const givesWayTo = (mine: string, served: string | null): string | null => (served === mine ? null : served);

/** Whether this tab may reload by itself for `build`: once per build, so that two servers with different builds can't keep it reloading. */
export function mayReloadFor(build: string, store: Pick<Storage, "getItem">): boolean {
  try {
    return !(store.getItem(RELOADED_KEY) ?? "").split(" ").includes(build);
  } catch {
    return false;
  }
}

/** Notes a reload for `build`; false when that can't be stored. */
export function noteReloadFor(build: string, store: Pick<Storage, "getItem" | "setItem">): boolean {
  try {
    store.setItem(RELOADED_KEY, `${store.getItem(RELOADED_KEY) ?? ""} ${build}`.trim());
    return true;
  } catch {
    return false;
  }
}

/** The build the server has now; null when it can't be reached or answers something else (a login page). */
async function servedBuild(): Promise<string | null> {
  try {
    const res = await fetch("/", { cache: "no-store" });
    return res.ok ? buildOf(await res.text()) : null;
  } catch {
    return null;
  }
}

/** Reloads into `build` by itself: only while hidden, with no dialog open (it may hold typed text, or the 24 words). */
async function giveWay(build: string): Promise<void> {
  const free = () => document.visibilityState === "hidden" && document.querySelector('[role="dialog"]') === null;
  if (!free() || !mayReloadFor(build, sessionStorage)) return;
  if ((await servedBuild()) !== build || !free()) return;
  if ((await saveEditors()) && free() && noteReloadFor(build, sessionStorage)) location.reload();
}

/** True when another version of Velvet is open in this browser and this page isn't the server's build any more. */
export function useUpdated(): boolean {
  const engine = useEngine();
  const [newer, setNewer] = useState<string | null>(null);

  useEffect(() => {
    const mine = buildOf(document.head.innerHTML);
    if (engine === null || mine === null || typeof BroadcastChannel === "undefined") return;
    let channel: BroadcastChannel | null = null;
    const say = (type: Message["type"]) => channel?.postMessage({ build: mine, type } satisfies Message);
    let otherOpen = false;
    const check = async () => {
      const served = await servedBuild();
      if (served !== null) setNewer(givesWayTo(mine, served));
    };
    // Closed while the page is in the back/forward cache, which an open channel can keep it out of.
    const open = () => {
      if (channel !== null) return;
      channel = new BroadcastChannel(CHANNEL);
      channel.onmessage = (e: MessageEvent<Message>) => {
        if (e.data.build === mine) return;
        if (e.data.type === "bye") {
          setTimeout(() => void engine.call({ op: "reread" }).catch((err: unknown) => console.error("reread failed", err)), GONE_MS);
          return;
        }
        otherOpen = true;
        if (e.data.type === "hello") say("reply");
        void check();
      };
      say("hello");
    };
    const close = () => {
      say("bye");
      channel?.close();
      channel = null;
    };
    // The server may have been out of reach before.
    const onVisibility = () => {
      if (otherOpen && document.visibilityState === "visible") void check();
    };
    open();
    window.addEventListener("pageshow", open);
    window.addEventListener("pagehide", close);
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      close();
      window.removeEventListener("pageshow", open);
      window.removeEventListener("pagehide", close);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [engine]);

  useEffect(() => {
    if (newer === null) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const onVisibility = () => {
      clearTimeout(timer);
      if (document.visibilityState === "hidden") timer = setTimeout(() => void giveWay(newer), HIDDEN_MS);
    };
    onVisibility();
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [newer]);

  return newer !== null;
}
