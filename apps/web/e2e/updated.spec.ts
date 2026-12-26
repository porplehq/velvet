// A deploy while a tab is open: the old tab and a new one would each run an engine of their own, and neither would show
// what the other changes. The old one gives way (src/app/updated.ts).
import type { BrowserContext, Page } from "@playwright/test";
import { type Deploys, serveDeploys } from "./deploys";
import { expect, openApp, test as base } from "./fixtures";

const test = base.extend<{ deploys: Deploys; context: BrowserContext }>({
  // eslint-disable-next-line no-empty-pattern
  deploys: async ({}, use) => {
    const deploys = await serveDeploys();
    await use(deploys);
    await deploys.stop();
  },
  context: async ({ browser, deploys }, use) => {
    const context = await browser.newContext({ baseURL: deploys.url });
    await use(context);
    await context.close();
  },
});

/** The build a page runs, as deploys.ts names them. */
const buildOf = (page: Page) => page.evaluate(() => /-([bc])\.js$/.exec(document.querySelector<HTMLScriptElement>("script[src*='/assets/index-']")!.src)?.[1] ?? "a");
const notice = (page: Page) => page.getByText("Velvet was updated.");
const row = (page: Page, title: string) => page.getByTestId("task-row").filter({ hasText: title });

/** Hides or shows the page as the browser does (a page of Playwright's is always visible), also after a reload. */
async function setVisible(page: Page, visible: boolean) {
  const set = (v: boolean) => {
    Object.defineProperty(document, "visibilityState", { value: v ? "visible" : "hidden", configurable: true });
    document.dispatchEvent(new Event("visibilitychange"));
  };
  await page.addInitScript(set, visible);
  await page.evaluate(set, visible);
}

/** Counts the page's loads from now on. */
function loads(page: Page): () => number {
  let n = 0;
  page.on("domcontentloaded", () => n++);
  return () => n;
}

async function addTask(page: Page, title: string) {
  await page.getByRole("button", { name: "Add a task" }).first().click();
  await page.getByPlaceholder("Title").fill(title);
  await page.keyboard.press("Enter");
  await expect(row(page, title)).toBeVisible();
  await page.keyboard.press("Escape");
}

test("a visible old tab says so and keeps what is typed; Reload brings the new version", async ({ context, deploys }) => {
  const old = await context.newPage();
  await openApp(old);
  await old.getByRole("button", { name: "Add a task" }).first().click();
  await old.getByPlaceholder("Title").fill("Typed");

  deploys.build = "b";
  const fresh = await context.newPage();
  await openApp(fresh);
  await expect(notice(old)).toBeVisible();
  await expect(notice(fresh)).toHaveCount(0);
  const other = await context.newPage(); // a second look at the new version's engine
  await openApp(other);
  await expect(old.getByPlaceholder("Title")).toHaveValue("Typed");
  expect(await buildOf(old)).toBe("a");

  await old.getByRole("button", { name: "Reload" }).click();
  await expect.poll(() => buildOf(old).catch(() => "")).toBe("b");
  await expect(row(old, "Typed")).toHaveCount(1);
  await expect(row(other, "Typed")).toHaveCount(1);
  await expect(notice(old)).toHaveCount(0);
  // One engine again: each shows what the other adds.
  await addTask(fresh, "From the new tab");
  await expect(row(old, "From the new tab")).toBeVisible();
});

test("what the old tab changed shows in the new one once the old one is gone", async ({ context, deploys }) => {
  const old = await context.newPage();
  await openApp(old);
  deploys.build = "b";
  const fresh = await context.newPage();
  await openApp(fresh);
  // Its first sync reads the tasks again: only after that does it miss what the old tab does.
  await expect.poll(() => fresh.evaluate(() => window.__velvet!.syncState.lastSyncedMs)).not.toBeNull();
  await fresh.waitForTimeout(3000);
  await addTask(old, "From the old tab");
  await old.close();
  await expect(row(fresh, "From the old tab")).toBeVisible();
});

test("a hidden old tab saves what is typed and reloads once", async ({ context, deploys }) => {
  const old = await context.newPage();
  await openApp(old);
  await old.getByRole("button", { name: "Add a task" }).first().click();
  await old.getByPlaceholder("Title").fill("Typed");
  await setVisible(old, false);
  const reloads = loads(old);

  deploys.build = "b";
  const fresh = await context.newPage();
  await openApp(fresh);
  await expect.poll(() => buildOf(old).catch(() => ""), { timeout: 20_000 }).toBe("b");
  await expect(row(old, "Typed")).toHaveCount(1);
  await addTask(fresh, "From the new tab");
  await expect(row(old, "From the new tab")).toBeVisible();
  await old.waitForTimeout(7000);
  expect(reloads()).toBe(1);
});

test("a hidden old tab with a dialog open waits", async ({ context, deploys }) => {
  const old = await context.newPage();
  await openApp(old);
  await old.getByRole("button", { name: "Settings" }).click();
  await expect(old.getByRole("dialog")).toBeVisible();
  await setVisible(old, false);
  deploys.build = "b";
  await openApp(await context.newPage());
  await expect(notice(old)).toBeAttached();
  await old.waitForTimeout(7000);
  expect(await buildOf(old)).toBe("a");
});

test("after a server went back to an older version, the newer tab gives way", async ({ context, deploys }) => {
  deploys.build = "b";
  const newer = await context.newPage();
  await openApp(newer);
  deploys.build = "a";
  const older = await context.newPage();
  await openApp(older);
  await expect(notice(newer)).toBeVisible();
  await expect(notice(older)).toHaveCount(0);
});

test("a hidden tab whose server keeps changing builds stops reloading", async ({ context, deploys }) => {
  // One visible tab of each build: the third always hears of the build it doesn't have.
  await openApp(await context.newPage());
  deploys.build = "b";
  await openApp(await context.newPage());
  const page = await context.newPage();
  await openApp(page);
  await setVisible(page, false);
  const reloads = loads(page);
  // Each load gets the other build than the one before.
  page.on("domcontentloaded", () => (deploys.build = deploys.build === "a" ? "b" : "a"));
  deploys.build = "a";
  await page.reload();
  await expect.poll(reloads, { timeout: 30_000 }).toBe(3); // the test's, and one for each build
  await page.waitForTimeout(15_000);
  expect(reloads()).toBe(3);
});
