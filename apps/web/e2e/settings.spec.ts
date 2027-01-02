import { readFileSync } from "node:fs";
import path from "node:path";
import type { Locator, Page } from "@playwright/test";
import type { Command } from "../src/core/generated/Command";
import type { CommandOutput } from "../src/core/generated/CommandOutput";
import { expect, holdCommands, offerMicrosoft, openApp, velvetAdmin, routeSync, signUp, syncTarget, test, writeSettings } from "./fixtures";

const exec = (page: Page, command: Command) => page.evaluate((c) => window.__velvet!.call<CommandOutput>({ op: "exec", command: c }), command);
const syncNow = (page: Page) => page.evaluate(() => window.__velvet!.call({ op: "sync" }));
const syncButton = (page: Page, name: string | RegExp) => page.getByRole("button", { name });
const openSettings = async (page: Page) => {
  await page.getByRole("button", { name: "Settings" }).click();
  const dialog = page.getByRole("dialog", { name: "Settings" });
  await expect(dialog).toBeVisible();
  return dialog;
};

// Playwright routes requests made by the page and its dedicated workers, not by a SharedWorker, so the tests that
// fail the sync server run the engine as a dedicated worker (the app's own fallback when SharedWorker is missing).
const noShared = () => {
  delete (window as unknown as { SharedWorker?: unknown }).SharedWorker;
};

test("sync status offline then recovers", async ({ freshPage: page }) => {
  await page.addInitScript(noShared);
  await openApp(page);
  await syncNow(page);
  await expect(syncButton(page, /^Synced /)).toBeVisible();
  await page.route("**/sync/**", (r) => r.abort());
  await syncNow(page);
  await expect(syncButton(page, "Offline. Changes will sync when you're back online")).toBeVisible();
  await page.unroute("**/sync/**");
  await syncNow(page);
  await expect(syncButton(page, /^Synced /)).toBeVisible();
});

test("a sync that fails for another reason says so, then recovers", async ({ freshPage: page }) => {
  await page.addInitScript(noShared);
  await openApp(page);
  await syncNow(page);
  await expect(syncButton(page, /^Synced /)).toBeVisible();
  // A proxy in front of the server answers with a page of its own.
  await page.route("**/sync/s/**", (r) => r.fulfill({ status: 200, contentType: "text/html", body: "<html>Sign in to the network</html>" }));
  await syncNow(page);
  await expect(syncButton(page, "Couldn't sync. Velvet will try again.")).toBeVisible();
  await page.unroute("**/sync/s/**");
  await syncNow(page);
  await expect(syncButton(page, /^Synced /)).toBeVisible();
});

test("a disabled account says so", async ({ freshPage: page, sharedServer }) => {
  test.skip(sharedServer.dataDir === null, "needs the server's data dir (not available with VELVET_SYNC_TARGET)");
  await openApp(page, { paired: false });
  const { email } = await signUp(page);
  await page.getByTestId("list-card").first().waitFor();
  await velvetAdmin(sharedServer.dataDir!, ["disable", email]);
  await syncNow(page);
  await expect(syncButton(page, "This account is disabled. Ask the server's operator.")).toBeVisible();
  const dialog = await openSettings(page);
  await expect(dialog.getByText("This account is disabled. Ask the server's operator.")).toBeVisible();
});

test("settings shows sync status and syncs now", async ({ freshPage: page }) => {
  await openApp(page);
  const dialog = await openSettings(page);
  await dialog.getByRole("button", { name: "Sync now" }).click();
  await expect(dialog.getByText(/^Synced /)).toBeVisible();
});

/** Settings, "Import from another app". */
async function openImport(page: Page): Promise<Locator> {
  await (await openSettings(page)).getByRole("button", { name: "Import from another app" }).click();
  return importDialog(page);
}
const importDialog = (page: Page) => page.getByRole("dialog", { name: /^Import from / });

test("import synthetic takeout", async ({ freshPage: page }) => {
  await openApp(page);
  const dialog = await openImport(page);
  await dialog.getByLabel("Google Tasks export file").setInputFiles(path.join(import.meta.dirname, "fixtures", "takeout.json"));
  await expect(dialog.getByTestId("import-report")).toHaveText("1 list created, 5 tasks created, 0 tasks updated, 1 skipped");
  await dialog.getByRole("button", { name: "Close" }).click();
  await expect(page.getByRole("navigation", { name: "Sidebar" }).getByText("Imported Extras")).toBeVisible();
  await expect(page.getByTestId("task-title").filter({ hasText: "Imported alpha" })).toBeVisible();
  await expect(page.getByTestId("task-title").filter({ hasText: "Imported delta" })).toBeVisible();
});

test("Microsoft To Do isn't offered yet", async ({ freshPage: page }) => {
  await openApp(page);
  const dialog = await openImport(page);
  await expect(dialog.getByRole("button", { name: /^Google Tasks/ })).toBeVisible();
  await expect(dialog.getByRole("button", { name: /^Microsoft To Do/ })).toHaveCount(0);
});

test("import shows an error for a bad file", async ({ freshPage: page }) => {
  await openApp(page);
  const dialog = await openImport(page);
  await dialog.getByLabel("Google Tasks export file").setInputFiles({ name: "bad.json", mimeType: "application/json", buffer: Buffer.from("not json") });
  await expect(dialog.getByRole("alert")).toBeVisible();
  await expect(dialog.getByTestId("import-report")).toHaveCount(0);
});

test("importing json that is not a takeout shows an error and imports nothing", async ({ freshPage: page }) => {
  await openApp(page);
  const before = await page.evaluate(() => window.__velvet!.call<{ open: unknown[] }>({ op: "listView", key: "MyTasks" }));
  const dialog = await openImport(page);
  await dialog.getByLabel("Google Tasks export file").setInputFiles({ name: "other.json", mimeType: "application/json", buffer: Buffer.from("{}") });
  await expect(dialog.getByRole("alert")).toBeVisible();
  await expect(dialog.getByTestId("import-report")).toHaveCount(0);
  const after = await page.evaluate(() => window.__velvet!.call<{ open: unknown[] }>({ op: "listView", key: "MyTasks" }));
  expect(after.open).toEqual(before.open);
  expect(await page.evaluate(() => window.__velvet!.call<unknown[]>({ op: "lists" }))).toHaveLength(1);
});

const microsoftFile = path.resolve(import.meta.dirname, "../../../crates/velvet-core/tests/fixtures/microsoft_todo_small.json");

test("Microsoft To Do: the preview says what comes over, then the tasks are there, and a second import adds nothing", async ({ freshPage: page }) => {
  await openApp(page);
  await offerMicrosoft(page);
  // Nothing here yet: the empty list offers it.
  await page.getByTestId("empty-state").getByRole("button", { name: "Import from another app" }).click();
  const dialog = importDialog(page);
  const [chooser] = await Promise.all([page.waitForEvent("filechooser"), dialog.getByRole("button", { name: /^Microsoft To Do/ }).press("Enter")]);
  await chooser.setFiles(microsoftFile);
  await expect(dialog.getByTestId("import-preview")).toHaveText("6 tasks in 2 lists.");
  await expect(dialog.getByTestId("import-notes")).toContainText("Repeats to set up by hand: Thanksgiving");
  await expect(page.getByTestId("empty-state")).toBeVisible();

  const completed = dialog.getByRole("checkbox", { name: "Completed tasks too (4)" });
  await completed.check();
  await expect(dialog.getByTestId("import-preview")).toHaveText("10 tasks in 2 lists.");
  await completed.uncheck();
  await expect(dialog.getByTestId("import-preview")).toHaveText("6 tasks in 2 lists.");

  await dialog.getByRole("button", { name: "Import", exact: true }).click();
  await expect(dialog.getByTestId("import-added")).toHaveText("Added 6 tasks");
  await expect(dialog.getByTestId("import-notes")).toContainText("Repeats to set up by hand: Thanksgiving");
  await dialog.getByRole("button", { name: "Close" }).click();
  await expect(page.getByTestId("task-title").filter({ hasText: "Water the ferns" })).toBeVisible();
  await expect(page.getByRole("navigation", { name: "Sidebar" }).getByText("Home", { exact: true })).toBeVisible();

  const again = await openImport(page);
  await again.getByLabel("Microsoft To Do export file").setInputFiles(microsoftFile);
  await expect(again.getByTestId("import-preview")).toHaveText("Nothing new. 8 already here.");
  await expect(again.getByRole("button", { name: "Import", exact: true })).toBeDisabled();
});

test("Microsoft To Do: with the completed tasks ticked, they are imported too", async ({ freshPage: page }) => {
  await openApp(page);
  await offerMicrosoft(page);
  const dialog = await openImport(page);
  await dialog.getByLabel("Microsoft To Do export file").setInputFiles(microsoftFile);
  await dialog.getByRole("checkbox", { name: "Completed tasks too (4)" }).check();
  await expect(dialog.getByTestId("import-preview")).toHaveText("10 tasks in 2 lists.");
  await dialog.getByRole("button", { name: "Import", exact: true }).click();
  await expect(dialog.getByTestId("import-added")).toHaveText("Added 10 tasks");
});

test("an import can be left while it reads the file, but not while it imports", async ({ freshPage: page }) => {
  const reading = await holdCommands(page, ["PreviewImport", "ImportTasks"]);
  await openApp(page);
  await offerMicrosoft(page);
  const dialog = await openImport(page);
  await reading.hold();
  await dialog.getByLabel("Microsoft To Do export file").setInputFiles(microsoftFile);
  await expect(dialog.getByText("Reading the file…")).toBeVisible();
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(dialog).toHaveCount(0);

  // Its answer comes after the dialog was opened again: it isn't shown.
  await openImport(page);
  await reading.release();
  await page.evaluate(() => window.__velvet!.call({ op: "lists" }));
  await expect(dialog.getByRole("button", { name: /^Microsoft To Do/ })).toBeEnabled();
  await expect(dialog.getByTestId("import-preview")).toHaveCount(0);

  await dialog.getByLabel("Microsoft To Do export file").setInputFiles(microsoftFile);
  await expect(dialog.getByTestId("import-preview")).toBeVisible();
  await reading.hold();
  await dialog.getByRole("button", { name: "Import", exact: true }).click();
  await expect(dialog.getByText("Importing…")).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeDisabled();
  await page.keyboard.press("Escape");
  await reading.release();
  await expect(dialog.getByTestId("import-added")).toHaveText("Added 6 tasks");
});

test("the import keeps the keyboard focus, and gives it back to Settings", async ({ freshPage: page }) => {
  await openApp(page);
  await offerMicrosoft(page);
  const dialog = await openImport(page);
  await dialog.getByLabel("Microsoft To Do export file").setInputFiles(microsoftFile);
  await expect(dialog.getByTestId("import-preview")).toBeFocused();
  const completed = dialog.getByRole("checkbox", { name: "Completed tasks too (4)" });
  await completed.focus();
  await page.keyboard.press("Space");
  await expect(dialog.getByTestId("import-preview")).toHaveText("10 tasks in 2 lists.");
  await expect(completed).toBeFocused();
  await dialog.getByRole("button", { name: "Import", exact: true }).press("Enter");
  await expect(dialog.getByTestId("import-added")).toBeFocused();
  await dialog.getByRole("button", { name: "Close" }).press("Enter");
  await expect(dialog).toHaveCount(0);
  await expect(page.getByRole("button", { name: /^Settings/ })).toBeFocused();
});

test("a file that isn't from Microsoft To Do shows an error, and another can be chosen", async ({ freshPage: page }) => {
  await openApp(page);
  await offerMicrosoft(page);
  const dialog = await openImport(page);
  const file = dialog.getByLabel("Microsoft To Do export file");
  await file.setInputFiles({ name: "bad.json", mimeType: "application/json", buffer: Buffer.from("not json") });
  await expect(dialog.getByRole("alert")).toBeVisible();
  await file.setInputFiles(microsoftFile);
  await expect(dialog.getByTestId("import-preview")).toBeVisible();
  await expect(dialog.getByRole("alert")).toHaveCount(0);
});

test("export downloads json", async ({ freshPage: page }) => {
  await openApp(page);
  await exec(page, { AddTask: { list: "MyTasks", parent: null, title: "Exported task", details: "", when: null, deadline: null, starred: false, repeat: null } });
  const dialog = await openSettings(page);
  const [download] = await Promise.all([page.waitForEvent("download"), dialog.getByRole("button", { name: "Velvet backup" }).click()]);
  expect(download.suggestedFilename()).toMatch(/^velvet-export-\d{4}-\d{2}-\d{2}\.json$/);
  const file = await download.path();
  const text = readFileSync(file, "utf8");
  expect(() => JSON.parse(text)).not.toThrow();
  expect(text).toContain("Exported task");
});

test("Taskwarrior JSON exports and imports into a fresh profile with the counts shown", async ({ freshPage: page, browser }) => {
  await openApp(page);
  await exec(page, { AddTask: { list: "MyTasks", parent: null, title: "Carried task", details: "", when: null, deadline: null, starred: false, repeat: null } });
  const dialog = await openSettings(page);
  const [download] = await Promise.all([page.waitForEvent("download"), dialog.getByRole("button", { name: "Taskwarrior JSON", exact: true }).click()]);
  expect(download.suggestedFilename()).toMatch(/^velvet-taskwarrior-\d{4}-\d{2}-\d{2}\.json$/);
  const text = readFileSync(await download.path(), "utf8");
  expect(text).toContain("Carried task");

  // A second, fresh profile (its own storage).
  const context = await browser.newContext();
  const other = await context.newPage();
  await openApp(other);
  const d2 = await openImport(other);
  await d2.getByLabel("Taskwarrior export file").setInputFiles({ name: "tw.json", mimeType: "application/json", buffer: Buffer.from(text) });
  await expect(d2.getByTestId("tw-preview")).toHaveText("1 new, 0 already here, 0 unreadable");
  await d2.getByRole("button", { name: "Import", exact: true }).click();
  await expect(d2.getByTestId("import-added")).toHaveText("Added 1 task");
  await d2.getByRole("button", { name: "Close" }).click();
  await expect(other.getByTestId("task-title").filter({ hasText: "Carried task" })).toBeVisible();

  // Importing the same file again finds nothing new: Import is off.
  const d3 = await openImport(other);
  await d3.getByLabel("Taskwarrior export file").setInputFiles({ name: "tw.json", mimeType: "application/json", buffer: Buffer.from(text) });
  await expect(d3.getByTestId("tw-preview")).toHaveText("0 new, 1 already here, 0 unreadable");
  await expect(d3.getByRole("button", { name: "Import", exact: true })).toBeDisabled();
  await context.close();
});

test("reminder time and theme are saved per device", async ({ freshPage: page }) => {
  await openApp(page);
  const dialog = await openSettings(page);
  await dialog.getByRole("combobox", { name: "Reminder time for date-only tasks" }).click();
  await page.getByRole("option", { name: "Off" }).click();
  await dialog.getByRole("combobox", { name: "Theme" }).click();
  await page.getByRole("option", { name: "Dark" }).click();
  const prefs = await page.evaluate(() => JSON.parse(localStorage.getItem("velvet.prefs")!) as { reminderMinutes: number | null; theme: string });
  expect(prefs).toMatchObject({ reminderMinutes: null, theme: "dark" });
});

test("offline shows in the status with the shared engine worker", async ({ freshPage: page }) => {
  // This is the SharedWorker path (no noShared), which neither page.route nor setOffline reaches. So the account's
  // stored server is moved to an address that refuses connections: the engine's own request fails the way a lost
  // network does.
  await openApp(page);
  await writeSettings(page, { server: "http://127.0.0.1:1/sync" });
  await syncNow(page);
  await expect(syncButton(page, "Offline. Changes will sync when you're back online")).toBeVisible({ timeout: 15_000 });
  // Still usable offline.
  await exec(page, { AddTask: { list: "MyTasks", parent: null, title: "While offline", details: "", when: null, deadline: null, starred: false, repeat: null } });
  await expect(page.getByTestId("task-title").filter({ hasText: "While offline" })).toBeVisible();
});

test("settings About shows the version, build and the server's version", async ({ freshPage: page }) => {
  await openApp(page);
  const dialog = await openSettings(page);
  const about = dialog.getByRole("region", { name: "About" });
  const cargo = readFileSync(path.resolve(import.meta.dirname, "../../../crates/velvet-server/Cargo.toml"), "utf8");
  const version = /^version = "([^"]+)"/m.exec(cargo)![1];
  await expect(about.getByText("Version", { exact: true })).toBeVisible();
  await expect(about.getByText(version, { exact: true }).first()).toBeVisible();
  await expect(about.getByText(/^([0-9a-f]{7}|dev)$/)).toBeVisible();
  // The server row appears once the server's info arrives (the test server is this checkout's build, so the same version).
  await expect(about.getByText("Server", { exact: true })).toBeVisible();
  await expect(about.getByText("Source code")).toBeVisible();
});

test("a dot on Settings says the server's version differs, and Settings says which to update", async ({ freshPage: page }) => {
  // Routed, so the engine is a dedicated worker whose requests the test can answer.
  let version: string | null = null;
  await routeSync(page, syncTarget);
  await page.route("**/sync/**/info", async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, json: { ...((await response.json()) as object), ...(version && { version }) } });
  });
  await openApp(page);
  const dot = page.getByTestId("settings-dot").locator(".MuiBadge-dot");
  const dialog = await openSettings(page);
  const about = dialog.getByRole("region", { name: "About" });
  await expect(about.getByText("Server", { exact: true })).toBeVisible();
  await expect(about.getByText("different versions")).toHaveCount(0);
  await expect(dot).toHaveClass(/MuiBadge-invisible/);
  // The server was updated; the next start finds out, before Settings is opened.
  version = "999.0.0";
  await page.reload();
  await expect(dot).not.toHaveClass(/MuiBadge-invisible/);
  await page.getByRole("button", { name: "Settings (app and server versions differ)" }).click();
  await expect(about.getByText("999.0.0")).toBeVisible();
  await expect(about.getByText(/different versions.*Reload this page/)).toBeVisible();
});

test("a version that the server dropped stops syncing, and goes on once the server supports it again", async ({ freshPage: page }) => {
  let min: string | null = null;
  await routeSync(page, syncTarget);
  await page.route("**/sync/**/info", async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, json: { ...((await response.json()) as object), min_app: min } });
  });
  await openApp(page);
  const synced = page.getByRole("button", { name: /^Synced / });
  await expect(synced).toBeVisible();
  // As if it was asked over an hour ago.
  min = "999.0.0";
  await writeSettings(page, { minApp: { server: `${new URL(page.url()).origin}/sync`, min: null, asked_ms: 0 } });
  await synced.click();
  await expect(page.getByRole("button", { name: "Update Velvet to keep syncing" })).toBeVisible();
  // Nobody asks for this sync: the page is only looked at again.
  min = null;
  await page.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
  await expect(synced).toBeVisible();
});
