/**
 * Screenshot baselines of the main screens, in light and dark, taken with Chromium (the "visual" project).
 *
 * Determinism: each test runs in its own context with a fixed time zone (UTC), locale and colour scheme, a fixed
 * viewport, a frozen page clock (`page.clock`) and the engine's own clock moved to the same instant with the
 * test-only `testNow` request. Seeded data is created through the engine. The one time-relative or random bit of
 * chrome (the sync-status button, whose label says "Synced 2 minutes ago", completion dates, which the core takes from
 * the real clock, and generated sync keys) is masked.
 *
 * Baselines live in `e2e/__screenshots__/` and are generated on Windows. Fonts render differently on Linux, so on
 * CI (and any non-Windows machine) this project is left out unless `VELVET_VISUAL=1` is set (see `playwright.config.ts`). On Windows outside CI it runs with the
 * rest of the e2e suite. To regenerate after an intended UI change (needs the wasm build tools on PATH, as for any
 * e2e run), from `apps/web`:
 *
 *   npx playwright test --project=visual --update-snapshots
 *
 * and review the changed images before committing them. To run the check alone: `npx playwright test --project=visual`.
 * Set `VELVET_VISUAL=1` to run the project on CI or on a non-Windows machine.
 */
import path from "node:path";
import type { Locator, Page } from "@playwright/test";
import type { Command } from "../src/core/generated/Command";
import type { CommandOutput } from "../src/core/generated/CommandOutput";
import type { NewTask } from "../src/core/generated/NewTask";
import type { RepeatRule } from "../src/core/generated/RepeatRule";
import type { When } from "../src/core/generated/When";
import { expect, offerMicrosoft, openApp, signUp, test } from "./fixtures";

/** Thursday 2026-12-03, 10:00 UTC. */
const NOW = new Date(Date.UTC(2026, 11, 3, 10, 0));
const THEMES = ["light", "dark"] as const;
type Theme = (typeof THEMES)[number];

const exec = (page: Page, command: Command) => page.evaluate((c) => window.__velvet!.call<CommandOutput>({ op: "exec", command: c }), command);

type Extra = { parent?: string | null; details?: string; when?: When | null; deadline?: string | null; starred?: boolean; repeat?: RepeatRule | null; list?: "MyTasks" | { Named: string } };

async function addTask(page: Page, title: string, extra: Extra = {}): Promise<string> {
  const out = await exec(page, {
    AddTask: {
      list: extra.list ?? "MyTasks",
      parent: extra.parent ?? null,
      title,
      details: extra.details ?? "",
      when: extra.when ?? null,
      deadline: extra.deadline ?? null,
      starred: extra.starred ?? false,
      repeat: extra.repeat ?? null,
    },
  });
  return (out as { Task: string }).Task;
}

const daily: RepeatRule = { freq: "Daily", interval: 1, weekdays: [], monthly: null, end: "Never" };
const card = (page: Page, name = "My Tasks") => page.getByRole("region", { name });
const row = (scope: Locator, title: string) => scope.getByTestId("task-row").filter({ has: scope.page().getByTestId("task-title").filter({ hasText: new RegExp(`^${title}$`) }) });

/** A task of every chip type, a subtask pair, details, and a completed task of each kind; and a second, empty-ish list. */
async function seed(page: Page) {
  await exec(page, { CreateList: { name: "Errands" } });
  await addTask(page, "Plan the week", { details: "Calendar, goals and a shopping list", when: { At: "2026-12-03T14:00:00Z" }, starred: true });
  await addTask(page, "Pay rent", { deadline: "2026-12-05" });
  await addTask(page, "Renew passport", { when: { AllDay: "2026-12-01" }, deadline: "2026-12-10" });
  await addTask(page, "Water plants", { when: { AllDay: "2026-12-03" }, repeat: daily });
  await addTask(page, "Weekly review", { when: { At: "2026-12-06T09:30:00Z" }, repeat: { ...daily, freq: "Weekly", weekdays: ["Sun"] } });
  const parent = await addTask(page, "Plan the trip");
  await addTask(page, "Book flights", { parent });
  await addTask(page, "Reserve a hotel", { parent, when: { AllDay: "2026-12-04" } });
  const done = await addTask(page, "Send invoices");
  // Far ahead: the next one is the first after both its date and the real day, so this keeps it the same every day.
  const doneRepeat = await addTask(page, "Take vitamins", { when: { AllDay: "2090-01-01" }, repeat: daily });
  // Completion times come from the engine's real clock at one-second resolution, and the completed list shows the
  // newest first (ties broken by uuid, which is random). Complete them a second apart so the order is fixed.
  await exec(page, { Complete: { id: doneRepeat } });
  await page.waitForTimeout(1100);
  await exec(page, { Complete: { id: done } });
  await addTask(page, "Post parcel", { list: { Named: "Errands" }, when: { AllDay: "2026-12-04" } });
  await addTask(page, "Buy stamps", { list: { Named: "Errands" } });
}

type Ctx = {
  page: Page;
  theme: Theme;
  /** Compares the viewport with the baseline `<name>-<theme>.png`. */
  shot(name: string): Promise<void>;
  /** The same, for one element. */
  shotOf(name: string, target: Locator): Promise<void>;
};

type Opts = { viewport?: { width: number; height: number }; paired?: boolean; seed?: boolean };

/** Registers `name` once per theme. */
function visual(name: string, opts: Opts, run: (c: Ctx) => Promise<void>) {
  for (const theme of THEMES) {
    test(`${name} (${theme})`, async ({ browser }) => {
      test.skip(browser.browserType().name() !== "chromium", "baselines are Chromium only");
      const context = await browser.newContext({
        viewport: opts.viewport ?? { width: 1512, height: 900 },
        deviceScaleFactor: 1,
        timezoneId: "UTC",
        locale: "en-US",
        colorScheme: theme,
      });
      const page = await context.newPage();
      try {
        await page.addInitScript((t) => {
          localStorage.setItem("velvet.prefs", JSON.stringify({ theme: t, remindersBannerDismissed: true }));
        }, theme);
        await page.clock.setFixedTime(NOW);
        await openApp(page, { paired: opts.paired });
        await page.evaluate((ms) => window.__velvet!.call({ op: "testNow", ms }), NOW.getTime());
        if (opts.seed !== false && opts.paired !== false) {
          await seed(page);
          await page.getByTestId("list-card").nth(1).waitFor();
        }
        // The sync button's label is time-relative, and completion times come from the engine's real clock (which
        // `testNow` does not move), so "Completed: Fri, Dec 4" is the real day. Test accounts have random addresses.
        const mask = (p: Page) => [p.locator('button[aria-label^="Sync"], button[aria-label^="Not synced"], button[aria-label^="Offline"]'), p.getByText(/^Completed: /), p.getByText(/^Signed in as /)];
        const settle = async () => {
          await page.evaluate(() => document.fonts.ready);
          // "Completed: Fri, Dec 4" varies in width with the real day; give the caption a fixed-size box, then mask it.
          await page.evaluate(() => {
            for (const el of document.querySelectorAll<HTMLElement>("*")) {
              if (el.children.length === 0 && /^Completed: /.test(el.textContent ?? "")) {
                Object.assign(el.style, { display: "inline-block", width: "160px", overflow: "hidden", whiteSpace: "nowrap", verticalAlign: "bottom" });
              }
            }
          });
          await page.waitForTimeout(250); // transitions of menus and dialogs
        };
        // A tight per-pixel colour threshold: Velvet's card and page colours differ only slightly (#131313 on #1f1f1f in
        // dark), so the default (0.2) treats them as equal and a whole layout change passes on text pixels alone.
        const options = { animations: "disabled", caret: "hide", threshold: 0.01, maxDiffPixelRatio: 0.01, mask: mask(page) } as const;
        await run({
          page,
          theme,
          shot: async (n) => {
            await settle();
            await expect(page).toHaveScreenshot(`${n}-${theme}.png`, options);
          },
          shotOf: async (n, target) => {
            await settle();
            await expect(target).toHaveScreenshot(`${n}-${theme}.png`, options);
          },
        });
      } finally {
        await context.close();
      }
    });
  }
}

const taskMenu = async (page: Page, title: string) => {
  const r = row(card(page), title);
  await r.hover();
  await r.getByRole("button", { name: "Task options" }).click();
  await page.getByRole("menu").waitFor();
};

// Board and cards

visual("board", {}, async ({ shot }) => {
  await shot("board");
});

visual("board wide", { viewport: { width: 2560, height: 1200 } }, async ({ shot }) => {
  await shot("board-wide");
});

visual("card with every chip type", {}, async ({ page, shotOf }) => {
  await shotOf("card-chips", card(page));
});

visual("completed section", {}, async ({ page, shotOf }) => {
  await card(page).getByRole("button", { name: /Completed/ }).click();
  await expect(card(page).getByTestId("next-chip")).toBeVisible();
  await shotOf("card-completed", card(page));
});

visual("task editor", {}, async ({ page, shotOf }) => {
  await row(card(page), "Plan the week").getByTestId("task-title").click();
  await expect(page.getByTestId("task-editor")).toBeVisible();
  await shotOf("card-editor", card(page));
});

visual("sidebar collapsed", {}, async ({ page, shot }) => {
  await page.getByRole("button", { name: "Main menu" }).click();
  await shot("board-sidebar-collapsed");
});

// Menus

visual("task menu", {}, async ({ page, shot }) => {
  await taskMenu(page, "Plan the week");
  await shot("menu-task");
});

visual("task menu, subtask", {}, async ({ page, shot }) => {
  await taskMenu(page, "Book flights");
  await shot("menu-task-subtask");
});

visual("list menu", {}, async ({ page, shot }) => {
  await card(page).getByRole("button", { name: "List options" }).click();
  await page.getByRole("menu").waitFor();
  await shot("menu-list");
});

visual("support menu", {}, async ({ page, shot }) => {
  await page.getByRole("button", { name: "Support" }).click();
  await page.getByRole("menu").waitFor();
  await shot("menu-support");
});

// Dialogs

visual("create dialog", {}, async ({ page, shot }) => {
  await page.getByRole("button", { name: "Create", exact: true }).click();
  await page.getByRole("dialog").getByPlaceholder("Add title").fill("Call the dentist");
  await shot("dialog-create");
});

visual("create dialog, repeat menu", {}, async ({ page, shot }) => {
  await page.getByRole("button", { name: "Create", exact: true }).click();
  await page.getByRole("dialog").getByRole("combobox", { name: "Repeat" }).click();
  await page.getByRole("listbox").waitFor();
  await shot("dialog-create-repeat-options");
});

visual("custom repeat dialog", {}, async ({ page, shot }) => {
  await page.getByRole("button", { name: "Create", exact: true }).click();
  const create = page.getByRole("dialog");
  await create.getByRole("combobox", { name: "Repeat" }).click();
  await page.getByRole("option", { name: "Custom…" }).click();
  await page.getByTestId("repeat-dialog").getByRole("combobox", { name: "Repeat unit" }).click();
  await page.getByRole("option", { name: "week" }).click();
  await page.getByTestId("repeat-dialog").getByRole("button", { name: "Monday" }).click();
  await shot("dialog-repeat");
});

visual("new list dialog", {}, async ({ page, shot }) => {
  await page.getByRole("navigation", { name: "Sidebar" }).getByRole("button", { name: "Create new list" }).click();
  await page.getByLabel("Enter name").fill("Reading");
  await shot("dialog-new-list");
});

visual("rename list dialog", {}, async ({ page, shot }) => {
  await card(page, "Errands").getByRole("button", { name: "List options" }).click();
  await page.getByRole("menuitem", { name: "Rename list" }).click();
  await page.getByLabel("Enter name").waitFor();
  await shot("dialog-rename-list");
});

visual("delete list dialog", {}, async ({ page, shot }) => {
  await card(page, "Errands").getByRole("button", { name: "List options" }).click();
  await page.getByRole("menuitem", { name: /Delete list/ }).click();
  await page.getByRole("dialog").getByText("Delete this list?").waitFor();
  await shot("dialog-delete-list");
});

visual("keyboard shortcuts dialog", {}, async ({ page, shot }) => {
  await page.getByRole("button", { name: "Support" }).click();
  await page.getByRole("menuitem", { name: "Keyboard shortcuts" }).click();
  await page.getByRole("dialog", { name: "Keyboard shortcuts" }).waitFor();
  await shot("dialog-shortcuts");
});

/** Version, build and server version change with every commit and release: show fixed text of the same width. */
async function stubAboutValues(page: Page) {
  const about = page.getByRole("dialog", { name: "Settings" }).getByRole("region", { name: "About" });
  for (const [label, text] of [["Version", "1.2.3"], ["Build", "abcdef0"], ["Server", "1.2.3"]] as const) {
    const row = about.locator("p").filter({ has: page.getByText(label, { exact: true }) });
    if ((await row.count()) === 0) continue;
    await row.locator("span").nth(1).evaluate((el, t) => (el.textContent = t), text);
  }
}

visual("settings dialog", {}, async ({ page, shot }) => {
  await page.getByRole("button", { name: "Settings" }).click();
  await page.getByRole("dialog", { name: "Settings" }).getByText(/^Signed in as /).waitFor();
  await page.getByRole("dialog", { name: "Settings" }).getByRole("region", { name: "About" }).getByText("Server", { exact: true }).waitFor();
  await stubAboutValues(page);
  await shot("dialog-settings");
});

visual("settings dialog, local only", { paired: false }, async ({ page, shot }) => {
  await page.getByRole("button", { name: "Use on this device only" }).click();
  await page.getByTestId("list-card").first().waitFor();
  await page.getByRole("button", { name: "Settings" }).click();
  await page.getByRole("dialog", { name: "Settings" }).waitFor();
  await stubAboutValues(page);
  await shot("dialog-settings-local");
});

visual("import dialog", { seed: false }, async ({ page, shot }) => {
  await page.getByRole("button", { name: "Import from another app" }).click();
  await page.getByRole("dialog", { name: "Import from another app" }).waitFor();
  await shot("dialog-import");
});

visual("import preview", { seed: false }, async ({ page, shot }) => {
  await offerMicrosoft(page);
  await page.getByRole("button", { name: "Import from another app" }).click();
  const file = path.resolve(import.meta.dirname, "../../../crates/velvet-core/tests/fixtures/microsoft_todo_small.json");
  await page.getByLabel("Microsoft To Do export file").setInputFiles(file);
  await page.getByTestId("import-preview").waitFor();
  await shot("dialog-import-preview");
});

visual("top bar, local only", { paired: false }, async ({ page, shot }) => {
  await page.getByRole("button", { name: "Use on this device only" }).click();
  await page.getByTestId("list-card").first().waitFor();
  await shot("board-local");
});

visual("join question", { paired: false }, async ({ page, shotOf }) => {
  // Another device holds a task on a key; this one is local with its own task.
  const other = await (await page.context().browser()!.newContext()).newPage();
  await openApp(other, { paired: false });
  const { email, password } = await signUp(other);
  await exec(other, { AddTask: { list: "MyTasks", parent: null, title: "Elsewhere", details: "", when: null, deadline: null, starred: false, repeat: null } });
  await other.evaluate(() => window.__velvet!.call({ op: "sync" }));
  const { words } = await other.evaluate((p) => window.__velvet!.call<{ words: string }>({ op: "showKey", password: p }), password);
  await other.context().close();
  await page.getByRole("button", { name: "Use on this device only" }).click();
  await page.getByTestId("list-card").first().waitFor();
  await addTask(page, "Here");
  await page.getByRole("button", { name: "Settings" }).click();
  const dialog = page.getByRole("dialog", { name: "Settings" });
  await dialog.getByRole("button", { name: "Turn on sync" }).click();
  await dialog.getByRole("button", { name: "Sign in", exact: true }).click();
  await dialog.getByRole("textbox", { name: "Email" }).fill(email);
  await dialog.getByLabel("Password", { exact: true }).fill(password);
  await dialog.getByRole("button", { name: "Sign in", exact: true }).click();
  await dialog.locator("input, textarea").and(dialog.getByLabel("Encryption key")).fill(words);
  await dialog.getByRole("button", { name: "Continue" }).click();
  // Only the question: the account and the key behind it are random.
  const question = page.getByRole("dialog", { name: /This account already has tasks/ });
  await question.waitFor();
  await shotOf("dialog-join-question", question);
});

// Pickers

visual("date picker in the create dialog", {}, async ({ page, shot }) => {
  await page.getByRole("button", { name: "Create", exact: true }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Date" }).click();
  await page.getByRole("grid").waitFor();
  await shot("picker-create-date");
});

visual("time dropdown in the create dialog", {}, async ({ page, shot }) => {
  await page.getByRole("button", { name: "Create", exact: true }).click();
  await page.getByRole("dialog").getByRole("combobox", { name: "Time" }).click();
  await page.getByRole("listbox").waitFor();
  await shot("picker-create-time");
});

visual("date and time picker from the editor", {}, async ({ page, shot }) => {
  await row(card(page), "Plan the week").getByTestId("task-title").click();
  await page.getByRole("button", { name: "Set date and time" }).click();
  await page.getByTestId("datetime-picker").waitFor();
  await shot("picker-datetime");
});

visual("deadline picker", {}, async ({ page, shot }) => {
  await taskMenu(page, "Pay rent");
  await page.getByRole("menuitem", { name: "Add deadline" }).click();
  await page.getByTestId("deadline-picker").waitFor();
  await shot("picker-deadline");
});

// Priorities and tags

/** Every priority, one of the user's own too, and tags that don't fit on one line. */
async function seedTags(page: Page) {
  const add = (title: string, extra: Partial<NewTask>) => exec(page, { AddTask: { list: "MyTasks", parent: null, title, details: "", when: null, deadline: null, starred: false, repeat: null, ...extra } });
  await exec(page, { ImportTaskwarrior: { json: JSON.stringify([{ uuid: "0b9f2c4e-6a1d-4f3e-9c2b-7d8e5f6a1b2c", status: "pending", entry: "20260101T000000Z", description: "Clean out the garage", priority: "later" }]) } });
  await add("Buy stamps", { tags: ["errand", "town"] });
  await add("Sort photos", { priority: "L" });
  await add("Book the dentist", { priority: "M", tags: ["phone"] });
  await add("Renew passport", { priority: "H", when: { AllDay: "2026-12-01" }, deadline: "2026-12-10", details: "Old one and two photos", tags: ["paperwork", "town", "abroad", "a-long-name-that-takes-most-of-a-line-by-itself", "photos"] });
  await expect(page.getByTestId("task-row")).toHaveCount(5);
}

visual("priorities and tags", { seed: false }, async ({ page, shotOf }) => {
  await seedTags(page);
  await shotOf("card-priority-tags", card(page));
});

visual("tag picker", { seed: false }, async ({ page, shot }) => {
  await seedTags(page);
  await row(card(page), "Book the dentist").getByTestId("task-title").click();
  await page.getByRole("button", { name: "Add tags" }).click();
  await page.getByTestId("tag-picker").waitFor();
  await shot("picker-tags");
});

visual("edit tags dialog", { seed: false }, async ({ page, shot }) => {
  await seedTags(page);
  await page.getByRole("button", { name: "Edit tags" }).click();
  await page.getByRole("dialog", { name: "Edit tags" }).getByRole("button", { name: "Rename phone" }).click();
  await shot("dialog-edit-tags");
});

visual("search by priority and tag", { seed: false }, async ({ page, shot }) => {
  await seedTags(page);
  await row(card(page), "Renew passport").getByRole("button", { name: "Tag town" }).click();
  await page.getByRole("button", { name: "Priority: Any priority" }).click();
  await page.getByRole("menuitemcheckbox", { name: "High" }).click();
  await shot("search-priority");
});

// Welcome, settings with a key, empty states

visual("welcome", { paired: false }, async ({ page, shot }) => {
  await expect(page.getByRole("heading", { name: "Welcome to Velvet" })).toBeVisible();
  // Shown once the server says anyone may sign up.
  await expect(page.getByRole("button", { name: "Create account" })).toBeVisible();
  await shot("welcome");
});

visual("welcome, create account", { paired: false }, async ({ page, shot }) => {
  await page.getByRole("button", { name: "Create account" }).click();
  await page.getByRole("textbox", { name: "Email" }).waitFor();
  await shot("welcome-create");
});

visual("welcome, sign in", { paired: false }, async ({ page, shot }) => {
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.getByRole("textbox", { name: "Email" }).waitFor();
  await shot("welcome-signin");
});

visual("empty list", { seed: false }, async ({ shot }) => {
  await shot("empty-board");
});

visual("all tasks complete", { seed: false }, async ({ page, shot }) => {
  const id = await addTask(page, "Only task");
  await exec(page, { Complete: { id } });
  await expect(page.getByRole("button", { name: "Completed (1)" })).toBeVisible();
  await shot("empty-done");
});

visual("starred, empty", { seed: false }, async ({ page, shot }) => {
  await page.getByRole("navigation", { name: "Sidebar" }).getByRole("link", { name: "Starred" }).click();
  await expect(page.getByText("No starred tasks")).toBeVisible();
  await shot("empty-starred");
});

visual("starred, with tasks", {}, async ({ page, shot }) => {
  await page.getByRole("navigation", { name: "Sidebar" }).getByRole("link", { name: "Starred" }).click();
  await expect(page.getByTestId("task-row")).toHaveCount(1);
  await shot("starred");
});
