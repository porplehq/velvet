import { describe, expect, it } from "vitest";
import { buildOf, givesWayTo, mayReloadFor, noteReloadFor } from "./updated";

const page = (script: string) => `<!doctype html><head><script type="module" crossorigin src="${script}"></script></head>`;

describe("which page gives way", () => {
  it("reads the build from the page's script", () => {
    expect(buildOf(page("/assets/index-AbC_-123.js"))).toBe("index-AbC_-123.js");
    // As the browser writes it back.
    expect(buildOf('<script type="module" crossorigin="" src="/assets/index-A.js"></script>')).toBe("index-A.js");
  });

  it("knows no build in development, or on a login page", () => {
    expect(buildOf(page("/src/main.tsx"))).toBeNull();
    expect(buildOf("<title>Sign in</title>")).toBeNull();
  });

  it("the page that isn't the server's build does, whichever is older", () => {
    expect(givesWayTo("a", "b")).toBe("b");
    expect(givesWayTo("b", "a")).toBe("a");
    expect(givesWayTo("b", "b")).toBeNull();
  });

  it("none does while the server's build isn't known", () => {
    expect(givesWayTo("a", null)).toBeNull();
  });
});

describe("a reload by itself", () => {
  const store = () => {
    const m = new Map<string, string>();
    return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => void m.set(k, v) };
  };

  it("happens once per build, so two builds served in turn end it", () => {
    const s = store();
    let reloads = 0;
    for (let i = 0; i < 10; i++) {
      const build = i % 2 === 0 ? "a" : "b";
      if (mayReloadFor(build, s) && noteReloadFor(build, s)) reloads++;
    }
    expect(reloads).toBe(2);
    expect(mayReloadFor("c", s)).toBe(true);
  });

  it("doesn't happen when that can't be noted", () => {
    const refuses = () => {
      throw new Error("no storage");
    };
    expect(mayReloadFor("a", { getItem: refuses })).toBe(false);
    expect(noteReloadFor("a", { getItem: () => null, setItem: refuses })).toBe(false);
  });
});
