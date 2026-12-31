// Priorities and tags: the line under the title, setting them, the picker, Edit tags, and search's two filters.
import type { Locator, Page } from "@playwright/test";
import type { Command } from "../src/core/generated/Command";
import type { CommandOutput } from "../src/core/generated/CommandOutput";
import type { ListView } from "../src/core/generated/ListView";
import type { NewTask } from "../src/core/generated/NewTask";
import { expect, openApp, test } from "./fixtures";

const exec = (page: Page, command: Command) => page.evaluate((c) => window.__velvet!.call<CommandOutput>({ op: "exec", command: c }), command);

async function addTask(page: Page, title: string, extra: Partial<NewTask> = {}): Promise<string> {
  const out = await exec(page, { AddTask: { list: "MyTasks", parent: null, title, details: "", when: null, deadline: null, starred: false, repeat: null, ...extra } });
  return (out as { Task: string }).Task;
}

/** A task as Taskwarrior has it: with a priority or tags Velvet itself wouldn't write. */
const importTask = (page: Page, description: string, extra: Record<string, unknown>) =>
  exec(page, { ImportTaskwarrior: { json: JSON.stringify([{ uuid: crypto.randomUUID(), status: "pending", entry: "20260101T000000Z", description, ...extra }]) } });

const card = (page: Page, name = "My Tasks") => page.getByRole("region", { name });
const row = (scope: Locator, title: string) => scope.getByTestId("task-row").filter({ has: scope.page().getByTestId("task-title").filter({ hasText: new RegExp(`^${title}$`) }) });
const line = (r: Locator) => r.getByTestId("task-line").locator("> *");

test("a row shows priority, date, deadline and tags in this order, and a completed one none of it", async ({ freshPage: page }) => {
  await openApp(page);
  const id = await addTask(page, "Renew passport", { priority: "H", when: { AllDay: "2031-05-06" }, deadline: "2031-05-07", tags: ["paperwork", "Errand"], starred: true });
  await addTask(page, "Plain");
  const r = row(card(page), "Renew passport");
  await expect(line(r)).toHaveText([/High$/, /May 6/, /May 7/, "#Errand", "#paperwork"]);
  await expect(r.getByRole("img", { name: "Priority high" })).toBeVisible();
  await expect(r.getByLabel("Tag Errand", { exact: true })).toBeVisible();
  await expect(row(card(page), "Plain").getByTestId("task-line")).toHaveCount(0);

  // The same in Starred, the agenda (on both its days) and search.
  const sidebar = page.getByRole("navigation", { name: "Sidebar" });
  await sidebar.getByRole("link", { name: "Starred" }).click();
  await expect(line(row(card(page, "Starred"), "Renew passport"))).toHaveCount(5);
  await sidebar.getByRole("link", { name: "Agenda" }).click();
  const agenda = card(page, "Agenda").getByTestId("task-row");
  await expect(agenda).toHaveCount(2);
  await expect(line(agenda.first())).toHaveText([/High$/, /May 6/, /May 7/, "#Errand", "#paperwork"]);
  await expect(line(agenda.last())).toHaveText([/High$/, /May 7/, "#Errand", "#paperwork"]);
  await page.keyboard.press("Control+f");
  await page.keyboard.type("passport");
  await expect(line(row(card(page, "Search results"), "Renew passport"))).toHaveCount(5);
  await page.keyboard.press("Escape");

  await sidebar.getByRole("link", { name: "All tasks" }).click();
  await exec(page, { Complete: { id } });
  await card(page).getByRole("button", { name: /Completed/ }).click();
  await expect(row(card(page), "Renew passport")).toBeVisible();
  await expect(row(card(page), "Renew passport").getByTestId("task-line")).toHaveCount(0);
});

test("priorities have their colours in light and dark, and one of the user's own is grey with its text", async ({ freshPage: page }) => {
  await openApp(page);
  for (const p of ["H", "M", "L"]) await addTask(page, p, { priority: p });
  await importTask(page, "own", { priority: "later" });
  const chip = (title: string) => row(card(page), title).getByTestId("priority-chip");
  for (const [scheme, colours] of [
    ["light", { H: "rgb(185, 58, 11)", M: "rgb(11, 98, 189)", L: "rgb(15, 112, 106)", own: "rgb(68, 71, 70)" }],
    ["dark", { H: "rgb(255, 155, 107)", M: "rgb(124, 184, 255)", L: "rgb(95, 208, 192)", own: "rgb(196, 199, 197)" }],
  ] as const) {
    await page.emulateMedia({ colorScheme: scheme });
    for (const [title, colour] of Object.entries(colours)) await expect(chip(title)).toHaveCSS("color", colour);
  }
  await expect(chip("own")).toContainText("later");
  await expect(chip("own")).toHaveAccessibleName("Priority later");
  // Filled for Velvet's three, an outline for the user's own.
  const fill = (title: string) => chip(title).locator("span").first().evaluate((el) => getComputedStyle(el).fontVariationSettings);
  expect(await fill("H")).toContain("1");
  expect(await fill("own")).toContain("0");
});

test("long tags stay inside a narrow card", async ({ freshPage: page }) => {
  await page.setViewportSize({ width: 400, height: 800 });
  await openApp(page);
  await addTask(page, "Many", { priority: "M", tags: ["a".repeat(120), "short", ...Array.from({ length: 8 }, (_, i) => `another-tag-${String.fromCharCode(97 + i)}`)] });
  const r = row(card(page), "Many");
  await expect(line(r)).toHaveCount(11);
  const box = (await r.boundingBox())!;
  for (const chip of await line(r).all()) {
    const b = (await chip.boundingBox())!;
    expect(b.x + b.width).toBeLessThanOrEqual(box.x + box.width);
    expect(b.height).toBeCloseTo(24, 1);
  }
  const main = await page.evaluate(() => ({ scroll: document.querySelector("main")!.scrollWidth, client: document.querySelector("main")!.clientWidth }));
  expect(main.scroll).toBe(main.client);
});

test("the printed list has priorities and tags", async ({ freshPage: page }) => {
  await openApp(page);
  await addTask(page, "Renew passport", { priority: "H", tags: ["paperwork"] });
  await page.evaluate(() => (window.print = () => {}));
  await card(page).getByRole("button", { name: "List options" }).click();
  await page.getByRole("menuitem", { name: "Print list" }).click();
  await page.emulateMedia({ media: "print" });
  for (const text of ["High", "#paperwork"]) {
    await expect(card(page).getByText(text)).toBeVisible();
    await expect(card(page).getByText(text)).toHaveCSS("color", "rgb(0, 0, 0)");
  }
});

const view = (page: Page) => page.evaluate(() => window.__velvet!.call<ListView>({ op: "listView", key: "MyTasks" }));
/** The open task as the core has it. */
const stored = async (page: Page, title: string) => (await view(page)).open.flatMap((n) => [n.task, ...n.subtasks]).find((t) => t.title === title);
const openMenu = async (r: Locator) => {
  await r.hover();
  await r.getByRole("button", { name: "Task options" }).click();
  return r.page().getByRole("menu");
};

test("the editor sets a priority, on a new task and on one there is, and keeps the user's own until another is picked", async ({ freshPage: page }) => {
  await openApp(page);
  await card(page).getByRole("button", { name: "Add a task" }).click();
  await page.keyboard.type("New one");
  const choice = page.getByRole("group", { name: "Priority" });
  await expect(choice.getByRole("button")).toHaveText(["None", "Low", "Medium", "High"]);
  await expect(choice.getByRole("button", { name: "None" })).toHaveAttribute("aria-pressed", "true");
  await choice.getByRole("button", { name: "High" }).click();
  await page.keyboard.press("Shift+Enter"); // the focus is back in the title
  await expect(row(card(page), "New one").getByRole("img", { name: "Priority high" })).toBeVisible();

  await row(card(page), "New one").click();
  await expect(choice.getByRole("button", { name: "High" })).toHaveAttribute("aria-pressed", "true");
  await choice.getByRole("button", { name: "None" }).click();
  await page.keyboard.press("Enter");
  await expect(row(card(page), "New one").getByTestId("priority-chip")).toHaveCount(0);

  await importTask(page, "Own", { priority: "later" });
  await row(card(page), "Own").click();
  await expect(choice.getByRole("button")).toHaveText(["None", "Low", "Medium", "High", "later"]);
  await expect(choice.getByRole("button", { name: "later" })).toHaveAttribute("aria-pressed", "true");
  // Another change leaves it as it is.
  await page.getByPlaceholder("Title").fill("Own value");
  await page.keyboard.press("Enter");
  await expect(row(card(page), "Own value").getByRole("img", { name: "Priority later" })).toBeVisible();
  await row(card(page), "Own value").click();
  await choice.getByRole("button", { name: "Low" }).click();
  await expect(choice.getByRole("button")).toHaveText(["None", "Low", "Medium", "High"]);
  await page.keyboard.press("Enter");
  await expect(row(card(page), "Own value").getByRole("img", { name: "Priority low" })).toBeVisible();
});

test("the task menu sets the priority", async ({ freshPage: page }) => {
  await openApp(page);
  await importTask(page, "Task", { priority: "later" });
  const r = row(card(page), "Task");
  let menu = await openMenu(r);
  await expect(menu.getByRole("menuitemradio", { name: "later" })).toHaveAttribute("aria-checked", "true");
  await menu.getByRole("menuitemradio", { name: "Medium" }).click();
  await expect(r.getByRole("img", { name: "Priority medium" })).toBeVisible();
  menu = await openMenu(r);
  await expect(menu.getByRole("menuitemradio", { name: "later" })).toHaveCount(0);
  await expect(menu.getByRole("menuitemradio", { name: "Medium" })).toHaveAttribute("aria-checked", "true");
  await menu.getByRole("menuitemradio", { name: "No priority" }).click();
  await expect(r.getByTestId("priority-chip")).toHaveCount(0);
  expect((await stored(page, "Task"))!.priority).toBeNull();
});

test("1, 2, 3 and 0 set the priority of the focused row, which keeps the focus as it moves", async ({ freshPage: page }) => {
  await openApp(page);
  for (const t of ["c", "b", "a"]) await addTask(page, t, { starred: true });
  await exec(page, { SetListSort: { list: "MyTasks", sort: "Priority" } });
  await exec(page, { SetStarredSort: { sort: "Priority" } });
  for (const name of ["My Tasks", "Starred"]) {
    if (name === "Starred") await page.getByRole("navigation", { name: "Sidebar" }).getByRole("link", { name: "Starred" }).click();
    const scope = card(page, name);
    const b = row(scope, "b");
    await b.focus();
    for (const [key, label] of [["1", "Priority high"], ["2", "Priority medium"], ["3", "Priority low"]] as const) {
      await page.keyboard.press(key);
      await expect(b.getByRole("img", { name: label })).toBeVisible();
      await expect(scope.getByTestId("task-title").first()).toHaveText("b");
      await expect(b).toBeFocused();
    }
    await page.keyboard.press("0");
    await expect(b.getByTestId("priority-chip")).toHaveCount(0);
    await expect(b).toBeFocused();
  }
  // Nothing with Ctrl, or from a field.
  await page.keyboard.press("Control+Shift+1");
  await expect(row(card(page, "Starred"), "b").getByTestId("priority-chip")).toHaveCount(0);
  await page.keyboard.press("Control+/");
  await expect(page.getByRole("dialog", { name: "Keyboard shortcuts" })).toContainText("1, 2, 3, 0");
});

test("lists and Starred sort by priority, with headings and no dragging", async ({ freshPage: page }) => {
  await openApp(page);
  await addTask(page, "none", { starred: true });
  await addTask(page, "low", { priority: "L", starred: true });
  await addTask(page, "high", { priority: "H", starred: true });
  await importTask(page, "own", { priority: "later", tags: ["starred"] });
  const headings = ["High", "Low", "later", "No priority"];
  const titles = ["high", "low", "own", "none"];
  await card(page).getByRole("button", { name: "List options" }).click();
  await page.getByRole("menuitemradio", { name: "Priority" }).click();
  await expect(card(page).getByTestId("date-heading")).toHaveText(headings);
  await expect(card(page).getByTestId("task-title")).toHaveText(titles);

  const from = (await row(card(page), "low").boundingBox())!;
  const to = (await row(card(page), "none").boundingBox())!;
  await page.mouse.move(from.x + 120, from.y + 10);
  await page.mouse.down();
  await page.mouse.move(to.x + 120, to.y + 10, { steps: 8 });
  await expect(page.locator("[data-dragging]")).toHaveCount(0);
  await page.mouse.up();
  await expect(card(page).getByTestId("task-title")).toHaveText(titles);

  await page.getByRole("navigation", { name: "Sidebar" }).getByRole("link", { name: "Starred" }).click();
  await card(page, "Starred").getByRole("button", { name: "List options" }).click();
  await page.getByRole("menuitemradio", { name: "Priority" }).click();
  await expect(card(page, "Starred").getByTestId("date-heading")).toHaveText(headings);
  await expect(card(page, "Starred").getByTestId("task-title")).toHaveText(titles);
});

const picker = (page: Page) => page.getByTestId("tag-picker");
const options = (page: Page) => picker(page).getByRole("option");
const editorTags = (page: Page) => page.getByTestId("task-editor").getByTestId("tag-chip").locator(".velvet-chip-text");

test("the picker lists tags on open tasks, ticks several, finds old ones and creates new ones", async ({ freshPage: page }) => {
  await openApp(page);
  await addTask(page, "Other", { tags: ["phone", "Home"] });
  await exec(page, { Complete: { id: await addTask(page, "Done", { tags: ["old-errand"] }) } });
  await card(page).getByRole("button", { name: "Add a task" }).click();
  await page.keyboard.type("Fresh");
  await page.getByRole("button", { name: "Add tags" }).click();
  const box = picker(page).getByRole("combobox", { name: "Search tags" });
  await expect(box).toBeFocused();
  await expect(options(page)).toHaveText(["#Home", "#phone"]);
  await options(page).filter({ hasText: "#phone" }).click();
  await expect(options(page).filter({ hasText: "#phone" })).toHaveAttribute("aria-selected", "true");
  // Typing finds a tag that is only on a completed task.
  await box.pressSequentially("old");
  await expect(options(page)).toHaveText(["#old-errand", /Create #old$/]);
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("Enter");
  await expect(box).toHaveValue("");
  // One that differs only in case is offered first.
  await box.pressSequentially("home");
  await expect(options(page)).toHaveText(["#Home", /Create #home$/]);
  await page.keyboard.press("ArrowDown"); // round from Create, which Enter means by itself
  await page.keyboard.press("Enter");
  // A new one: # dropped, spaces as -.
  await box.pressSequentially("#car wash");
  await expect(box).toHaveValue("car-wash");
  await expect(options(page)).toHaveText([/Create #car-wash$/]);
  await options(page).click();
  await expect(options(page)).toHaveText(["#car-wash", "#Home", "#old-errand", "#phone"]);
  await page.keyboard.press("Escape");
  await expect(picker(page)).toHaveCount(0);
  await expect(editorTags(page)).toHaveText(["#car-wash", "#Home", "#old-errand", "#phone"]);
  await page.getByRole("button", { name: "Remove tag old-errand" }).click();
  // Nothing is written before the editor saves.
  expect(await page.evaluate(() => window.__velvet!.call<{ name: string }[]>({ op: "tags" }).then((t) => t.map((x) => x.name)))).toEqual(["Home", "old-errand", "phone"]);
  await expect(page.getByPlaceholder("Title")).toBeFocused();
  await page.keyboard.press("Shift+Enter");
  await expect(row(card(page), "Fresh").getByTestId("tag-chip")).toHaveText(["#car-wash", "#Home", "#phone"]);
  expect((await stored(page, "Fresh"))!.tags).toEqual(["car-wash", "Home", "phone"]);
});

test("the picker says why a name is refused, in the core's words", async ({ freshPage: page }) => {
  await openApp(page);
  await addTask(page, "Task");
  await row(card(page), "Task").click();
  await page.getByRole("button", { name: "Add tags" }).click();
  const box = picker(page).getByRole("combobox", { name: "Search tags" });
  for (const [name, why] of [
    ["1st", "A tag can't start with 1."],
    ["TODO", "A tag can't be all capitals: Taskwarrior reserves those."],
    ["a,b", "A tag can't have commas."],
    ["starred", "Starred is the star, not a tag."],
  ] as const) {
    await box.fill(name);
    await expect(picker(page).getByRole("status")).toHaveText(why);
    await expect(options(page)).toHaveCount(0);
    await page.keyboard.press("Enter");
  }
  await expect(box).toHaveValue("starred");
  await page.keyboard.press("Escape");
  await expect(editorTags(page)).toHaveCount(0);
});

test("the picker works with the keyboard alone, and only changed tags are written", async ({ freshPage: page }) => {
  await openApp(page);
  await addTask(page, "Other", { tags: ["c"] });
  await addTask(page, "Task", { tags: ["a", "b"] });
  await row(card(page), "Task").focus();
  await page.keyboard.press("Enter");
  await page.getByRole("button", { name: "Add tags" }).press("Enter");
  await expect(options(page)).toHaveText(["#a", "#b", "#c"]);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter"); // a stays on
  await expect(options(page).filter({ hasText: "#a" })).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("Space"); // a off
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("Enter"); // c on
  await expect(options(page).filter({ hasText: "#a" })).toHaveAttribute("aria-selected", "false");
  await expect(options(page).filter({ hasText: "#c" })).toHaveAttribute("aria-selected", "true");
  // Another device's change meanwhile stays.
  const id = (await stored(page, "Task"))!.id;
  await exec(page, { UpdateTask: { id, patch: { add_tags: ["elsewhere"], remove_tags: ["b"] } } });
  await page.keyboard.press("Escape");
  await expect(page.getByPlaceholder("Title")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(row(card(page), "Task").getByTestId("tag-chip")).toHaveText(["#c", "#elsewhere"]);
});

const editTags = (page: Page) => page.getByRole("dialog", { name: "Edit tags" });
const undo = (page: Page) => page.getByTestId("snackbar").getByText("Undo").click();

test("Edit tags renames, merges and deletes a tag everywhere, each with one Undo", async ({ freshPage: page }) => {
  await openApp(page);
  await addTask(page, "One", { tags: ["home", "phone"] });
  await addTask(page, "Two", { tags: ["home"] });
  await exec(page, { Complete: { id: await addTask(page, "Three", { tags: ["home", "old"] }) } });
  // Not `card`: a dialog hides the page behind it from roles.
  const one = row(page.getByTestId("list-card").first(), "One").getByTestId("tag-chip");
  await page.getByRole("navigation", { name: "Sidebar" }).getByRole("button", { name: "Edit tags" }).click();
  const dialog = editTags(page);
  const listed = dialog.getByTestId("tag-row");
  await expect(listed).toHaveText([/#home\s*2/, /#old\s*0/, /#phone\s*1/]);

  // Rename, with the same rules as a new tag.
  await dialog.getByRole("button", { name: "Rename home" }).click();
  const name = dialog.getByRole("textbox", { name: "New name for home" });
  await expect(name).toBeFocused();
  await name.fill("1st");
  await page.keyboard.press("Enter");
  await expect(dialog.getByText("A tag can't start with 1.")).toBeVisible();
  await name.fill("#the house");
  await expect(name).toHaveValue("the-house");
  await page.keyboard.press("Enter");
  await expect(listed).toHaveText([/#old/, /#phone/, /#the-house\s*2/]);
  await expect(one).toHaveText(["#phone", "#the-house"]);
  await undo(page);
  await expect(one).toHaveText(["#home", "#phone"]);

  // Esc leaves the name, not the dialog.
  await dialog.getByRole("button", { name: "Rename home" }).click();
  await page.keyboard.press("Escape");
  await expect(name).toHaveCount(0);
  await expect(dialog).toBeVisible();

  // A name there is already asks first.
  await dialog.getByRole("button", { name: "Rename home" }).click();
  await name.fill("phone");
  await page.keyboard.press("Enter");
  const merge = page.getByRole("dialog", { name: "Merge into #phone?" });
  await merge.getByRole("button", { name: "Cancel" }).click();
  await expect(one).toHaveText(["#home", "#phone"]);
  await expect(name).toHaveValue("phone");
  await expect(name).toBeFocused();
  await page.keyboard.press("Enter");
  await merge.getByRole("button", { name: "Merge" }).click();
  await expect(listed).toHaveText([/#old/, /#phone\s*2/]);
  await undo(page);
  await expect(listed).toHaveText([/#home/, /#old/, /#phone/]);

  // Delete counts open and completed tasks.
  await dialog.getByRole("button", { name: "Delete home" }).click();
  const remove = page.getByRole("dialog", { name: "Remove #home from 3 tasks?" });
  await remove.getByRole("button", { name: "Remove" }).click();
  await expect(listed).toHaveText([/#old/, /#phone/]);
  await expect(one).toHaveText(["#phone"]);
  await undo(page);
  await expect(one).toHaveText(["#home", "#phone"]);
  await dialog.getByRole("button", { name: "Delete old" }).click();
  await expect(page.getByRole("dialog", { name: "Remove #old from 1 task?" })).toBeVisible();
});

test("a tag renamed from the picker is renamed in the open editor too", async ({ freshPage: page }) => {
  await openApp(page);
  await addTask(page, "Other", { tags: ["phone", "gone"] });
  await addTask(page, "Task", { tags: ["home"] });
  await row(card(page), "Task").click();
  await page.getByRole("button", { name: "Add tags" }).click();
  await options(page).filter({ hasText: "#phone" }).click();
  await options(page).filter({ hasText: "#gone" }).click();
  await picker(page).getByRole("button", { name: "Edit tags" }).click();
  const dialog = editTags(page);
  for (const [from, to] of [["home", "house"], ["phone", "calls"]] as const) {
    await dialog.getByRole("button", { name: `Rename ${from}` }).click();
    await page.keyboard.press("Control+a");
    await page.keyboard.type(to);
    await page.keyboard.press("Enter");
    await expect(dialog.getByRole("button", { name: `Rename ${to}` })).toBeVisible();
  }
  await dialog.getByRole("button", { name: "Delete gone" }).click();
  await page.getByRole("dialog", { name: /Remove #gone/ }).getByRole("button", { name: "Remove" }).click();
  await expect(dialog.getByTestId("tag-row")).toHaveCount(2);
  await dialog.getByRole("button", { name: "Close" }).click();
  await expect(editorTags(page)).toHaveText(["#calls", "#house"]);
  await expect(page.getByPlaceholder("Title")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(row(card(page), "Task").getByTestId("tag-chip")).toHaveText(["#calls", "#house"]);
  expect((await stored(page, "Other"))!.tags).toEqual(["calls"]);
});

const field = (page: Page) => page.getByRole("textbox", { name: "Search tasks" });
const results = (page: Page) => page.getByRole("region", { name: "Search results" });
const found = (page: Page) => results(page).getByTestId("task-title");
/** Ticks choices of one of search's filters. */
async function tick(page: Page, filter: string, ...choices: string[]) {
  await page.getByRole("button", { name: new RegExp(`^${filter}: `) }).click();
  for (const name of choices) await page.getByRole("menu", { name: filter }).getByRole("menuitemcheckbox", { name, exact: true }).click();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menu")).toHaveCount(0);
}

test("search filters by priority and tag, with an empty box too, and the address keeps them", async ({ freshPage: page }) => {
  await openApp(page);
  await addTask(page, "Plain");
  await addTask(page, "Low town", { priority: "L", tags: ["town"] });
  await addTask(page, "High phone", { priority: "H", tags: ["phone"] });
  await addTask(page, "High town", { priority: "H", tags: ["town"] });
  await importTask(page, "Own", { priority: "later" });
  await exec(page, { Complete: { id: await addTask(page, "Done", { priority: "H", tags: ["old"] }) } });

  await page.keyboard.press("Control+f");
  await expect(results(page)).toHaveCount(0);
  await page.getByRole("button", { name: "Priority: Any priority" }).click();
  await expect(page.getByRole("menu", { name: "Priority" }).getByRole("menuitemcheckbox")).toHaveText(["High", "Medium", "Low", "later", "No priority"]);
  await page.keyboard.press("Escape");
  await tick(page, "Priority", "High");
  await expect(found(page)).toHaveText(["High town", "High phone"]);
  await expect(page).toHaveURL(/priority=H/);
  // Any of several in one filter; both filters narrow.
  await tick(page, "Priority", "later", "No priority");
  await expect(found(page)).toHaveText(["High town", "High phone", "Plain", "Own"]);
  await expect(page.getByRole("button", { name: "Priority: 3 priorities" })).toBeVisible();
  await tick(page, "Tags", "#phone", "#town");
  await expect(found(page)).toHaveText(["High town", "High phone"]);
  await expect(page.getByRole("button", { name: "Tags: 2 tags" })).toBeVisible();
  await expect(page).toHaveURL(/priority=H&priority=later&priority=&tag=phone&tag=town/);
  await field(page).fill("phone");
  await expect(found(page)).toHaveText(["High phone"]);
  await page.reload();
  await expect(found(page)).toHaveText(["High phone"]);
  await expect(page.getByRole("button", { name: "Tags: 2 tags" })).toBeVisible();
  await page.getByRole("button", { name: /^Tags: / }).click();
  // Only on a completed task: not offered while completed tasks aren't searched.
  await expect(page.getByRole("menu", { name: "Tags" }).getByRole("menuitemcheckbox")).toHaveText(["#phone", "#town"]);
  await page.getByRole("menuitemradio", { name: "Any tag" }).click();
  await expect(page).not.toHaveURL(/tag=/);
  await tick(page, "Priority", "High", "later", "No priority");
  await expect(page.getByRole("button", { name: "Priority: Any priority" })).toBeVisible();

  // The completed one is a click away.
  await page.goto("/search?test=1&tag=old");
  await page.getByRole("button", { name: "Search completed tasks too" }).click();
  await expect(found(page)).toHaveText(["Done"]);
  // Names nothing has.
  await page.goto("/search?test=1&tag=nope&priority=nope");
  await expect(page.getByTestId("no-results")).toBeVisible();
  await expect(page.getByRole("button", { name: "Tags: #nope" })).toBeVisible();
});

test("a click on a tag opens search with it, not the task, and works from the keyboard and the editor", async ({ freshPage: page }) => {
  await openApp(page);
  await addTask(page, "Other", { tags: ["phone"] });
  await addTask(page, "Task", { tags: ["phone", "town"] });
  await row(card(page), "Task").getByRole("button", { name: "Tag phone" }).click();
  await expect(page).toHaveURL(/\/search\?test=1&q=&tag=phone$/);
  await expect(found(page)).toHaveText(["Task", "Other"]);
  await expect(page.getByTestId("task-editor")).toHaveCount(0);
  await expect(field(page)).toBeFocused();
  // In search it takes the place of the tag filtered by; what was typed stays.
  await field(page).fill("ta");
  await expect(found(page)).toHaveText(["Task"]);
  await row(results(page), "Task").getByRole("button", { name: "Tag town" }).click();
  await expect(page).toHaveURL(/q=ta&tag=town$/);
  await expect(page.getByTestId("task-editor")).toHaveCount(0);
  await page.getByRole("button", { name: "Close search" }).click();
  await expect(page).toHaveURL(/\/\?test=1$/);

  await row(card(page), "Other").getByRole("button", { name: "Tag phone" }).focus();
  await page.keyboard.press("Enter");
  await expect(found(page)).toHaveText(["Task", "Other"]);
  await page.keyboard.press("Escape");

  // From the editor, which saves first.
  await row(card(page), "Other").getByTestId("task-title").click();
  await page.getByPlaceholder("Title").fill("Another");
  await page.getByTestId("task-editor").getByRole("button", { name: "Tag phone", exact: true }).click();
  await expect(found(page)).toHaveText(["Task", "Another"]);
});

test("a tag renamed or deleted in Edit tags is followed or dropped by search's filter", async ({ freshPage: page }) => {
  await openApp(page);
  await addTask(page, "Task", { tags: ["home", "town"] });
  await page.goto("/search?test=1&tag=home&tag=town");
  await expect(found(page)).toHaveText(["Task"]);
  await page.getByRole("navigation", { name: "Sidebar" }).getByRole("button", { name: "Edit tags" }).click();
  await editTags(page).getByRole("button", { name: "Rename home" }).click();
  await page.keyboard.press("Control+a");
  await page.keyboard.type("house");
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/tag=house&tag=town$/);
  await editTags(page).getByRole("button", { name: "Delete house" }).click();
  await page.getByRole("dialog", { name: /Remove #house/ }).getByRole("button", { name: "Remove" }).click();
  await expect(page).toHaveURL(/q=&tag=town$/);
  await editTags(page).getByRole("button", { name: "Close" }).click();
  await expect(page.getByRole("button", { name: "Tags: #town" })).toBeVisible();
  await expect(found(page)).toHaveText(["Task"]);
});

test("search's field and filters fit a phone's width", async ({ freshPage: page }) => {
  await page.setViewportSize({ width: 400, height: 800 });
  await openApp(page);
  await addTask(page, "Task", { tags: ["phone"] });
  await page.goto("/search?test=1&tag=phone");
  await expect(found(page)).toHaveText(["Task"]);
  for (const target of [field(page), page.getByRole("button", { name: /^Tags: / }), page.getByRole("button", { name: /^Status: / }), page.getByRole("button", { name: "Settings" })]) {
    await target.scrollIntoViewIfNeeded();
    await expect(target).toBeInViewport({ ratio: 1 });
  }
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(400);
});

const title = (page: Page) => page.getByPlaceholder("Title");
/** Edit tags, opened from the picker of the editor that is open. */
async function editTagsFromPicker(page: Page) {
  await page.getByRole("button", { name: "Add tags" }).click();
  await picker(page).getByRole("button", { name: "Edit tags" }).click();
}
async function deleteTag(page: Page, tag: string) {
  await editTags(page).getByRole("button", { name: `Delete ${tag}` }).click();
  await page.getByRole("dialog", { name: new RegExp(`Remove #${tag} `) }).getByRole("button", { name: "Remove" }).click();
}

test("a result's editor stays open, with what was typed, when its task leaves the results", async ({ freshPage: page }) => {
  await openApp(page);
  const id = await addTask(page, "Task", { priority: "H", tags: ["errand"] });
  await addTask(page, "Other", { priority: "H" });

  // The tag filtered by is deleted from the editor itself: the filter goes, and with it every result.
  await page.goto("/search?test=1&tag=errand");
  await row(results(page), "Task").click();
  await title(page).fill("Task typed");
  await editTagsFromPicker(page);
  await deleteTag(page, "errand");
  await expect(page).toHaveURL(/\/search\?test=1&q=$/);
  await editTags(page).getByRole("button", { name: "Close" }).click();
  await expect(editTags(page)).toHaveCount(0);
  await expect(title(page)).toHaveValue("Task typed");
  await expect(title(page)).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("task-editor")).toHaveCount(0);
  await expect(results(page)).toHaveCount(0);
  expect(await stored(page, "Task typed")).toMatchObject({ tags: [], priority: "H" });

  // Another device's change takes the task out of the results, with others left and with none.
  for (const others of [true, false]) {
    await exec(page, { UpdateTask: { id, patch: { priority: "H", title: "Task" } } });
    await page.goto(`/search?test=1&q=${others ? "" : "task"}&priority=H`);
    await row(results(page), "Task").click();
    await title(page).fill("Task again");
    await exec(page, { UpdateTask: { id, patch: { priority: "L" } } });
    if (others) await expect(results(page).getByTestId("group-count")).toHaveText("1");
    else await expect(page.getByTestId("no-results")).toBeVisible();
    await expect(title(page)).toHaveValue("Task again");
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("task-editor")).toHaveCount(0);
    await expect(found(page)).toHaveText(others ? ["Other"] : []);
    expect((await stored(page, "Task again"))!.priority).toBe("L");
  }
});

test("an editor in Starred and the agenda stays open when its task leaves them", async ({ freshPage: page }) => {
  await openApp(page);
  const when = { AllDay: "2031-05-06" };
  const sidebar = page.getByRole("navigation", { name: "Sidebar" });
  await exec(page, { SetStarredSort: { sort: "Priority" } });
  for (const [name, patch] of [["Starred", { starred: false }], ["Agenda", { when: null }]] as const) {
    const id = await addTask(page, "Task", { priority: "H", when, starred: true });
    await addTask(page, "Other", { when, starred: true });
    await sidebar.getByRole("link", { name }).click();
    await row(card(page, name), "Task").click();
    await title(page).fill(`Typed in ${name}`);
    await exec(page, { UpdateTask: { id, patch } });
    await expect.poll(async () => await stored(page, "Task")).toMatchObject(patch);
    // The row above the change has been drawn.
    await exec(page, { UpdateTask: { id: (await stored(page, "Other"))!.id, patch: { details: "seen" } } });
    await expect(card(page, name).getByText("seen")).toBeVisible();
    await expect(title(page)).toHaveValue(`Typed in ${name}`);
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("task-editor")).toHaveCount(0);
    await expect(card(page, name).getByTestId("task-title")).toHaveText(["Other"]);
    expect(await stored(page, `Typed in ${name}`)).toMatchObject(patch);
    for (const t of ["Other", `Typed in ${name}`]) await exec(page, { DeleteTask: { id: (await stored(page, t))!.id } });
  }
});

test("Undo of a rename, a merge and a delete from the picker reaches the open editor", async ({ freshPage: page }) => {
  await openApp(page);
  await addTask(page, "Other", { tags: ["phone", "spare"] });
  await addTask(page, "Task", { tags: ["home", "gone"] });
  await row(card(page), "Task").click();
  await page.getByRole("button", { name: "Add tags" }).click();
  await options(page).filter({ hasText: "#spare" }).click();
  await picker(page).getByRole("button", { name: "Edit tags" }).click();
  const dialog = editTags(page);
  const rename = async (from: string, to: string) => {
    await dialog.getByRole("button", { name: `Rename ${from}` }).click();
    await page.keyboard.press("Control+a");
    await page.keyboard.type(to);
    await page.keyboard.press("Enter");
  };
  const undone = async () => {
    await undo(page);
    await expect(dialog.getByTestId("tag-row")).toHaveText([/#gone/, /#home/, /#phone/, /#spare/]);
  };
  await rename("home", "house");
  await expect(dialog.getByTestId("tag-row")).toHaveText([/#gone/, /#house/, /#phone/, /#spare/]);
  await undone();
  await rename("spare", "extra"); // only in the draft
  await expect(dialog.getByTestId("tag-row")).toHaveText([/#extra/, /#gone/, /#home/, /#phone/]);
  await undone();
  await rename("home", "phone");
  await page.getByRole("dialog", { name: "Merge into #phone?" }).getByRole("button", { name: "Merge" }).click();
  await expect(dialog.getByTestId("tag-row")).toHaveCount(3);
  await undone();
  await deleteTag(page, "gone");
  await expect(dialog.getByTestId("tag-row")).toHaveCount(3);
  await undone();
  await dialog.getByRole("button", { name: "Close" }).click();
  await expect(editorTags(page)).toHaveText(["#gone", "#home", "#spare"]);
  // What is saved goes by the names there are again.
  await page.getByRole("button", { name: "Remove tag home" }).click();
  await page.keyboard.press("Enter");
  await expect(row(card(page), "Task").getByTestId("tag-chip")).toHaveText(["#gone", "#spare"]);
  expect((await stored(page, "Other"))!.tags).toEqual(["phone", "spare"]);
});

test("Undo of a rename, a merge and a delete restores search's filter, from the button and with Ctrl+Z", async ({ freshPage: page }) => {
  await openApp(page);
  await addTask(page, "Task", { tags: ["home"] });
  await addTask(page, "Other", { tags: ["town"] });
  await page.goto("/search?test=1&tag=home");
  await expect(found(page)).toHaveText(["Task"]);
  const open = () => page.getByRole("navigation", { name: "Sidebar" }).getByRole("button", { name: "Edit tags" }).click();
  const rename = async (to: string) => {
    await editTags(page).getByRole("button", { name: "Rename home" }).click();
    await page.keyboard.press("Control+a");
    await page.keyboard.type(to);
    await page.keyboard.press("Enter");
  };
  await open();
  await rename("house");
  await expect(page).toHaveURL(/q=&tag=house$/);
  await undo(page);
  await expect(page).toHaveURL(/q=&tag=home$/);
  await rename("town");
  await page.getByRole("dialog", { name: "Merge into #town?" }).getByRole("button", { name: "Merge" }).click();
  await expect(page).toHaveURL(/q=&tag=town$/);
  await undo(page);
  await expect(page).toHaveURL(/q=&tag=home$/);
  await deleteTag(page, "home");
  await expect(page).toHaveURL(/q=$/);
  await editTags(page).getByRole("button", { name: "Close" }).click();
  await expect(editTags(page)).toHaveCount(0);
  await page.getByRole("button", { name: "Close search" }).focus();
  await page.keyboard.press("Control+z");
  await expect(page).toHaveURL(/q=&tag=home$/);
  await expect(found(page)).toHaveText(["Task"]);
});

test("a priority key that takes a result away moves the focus to the next row; one that moves it keeps it", async ({ freshPage: page }) => {
  await openApp(page);
  await exec(page, { SetListSort: { list: "MyTasks", sort: "Priority" } });
  for (const t of ["c", "b", "a"]) await addTask(page, t, { priority: "H" });
  await page.goto("/search?test=1&priority=H&priority=L");
  await expect(found(page)).toHaveText(["a", "b", "c"]);
  await row(results(page), "a").focus();
  await page.keyboard.press("3");
  await expect(found(page)).toHaveText(["b", "c", "a"]);
  await expect(row(results(page), "a")).toBeFocused();
  await row(results(page), "b").focus();
  await page.keyboard.press("2");
  await expect(found(page)).toHaveText(["c", "a"]);
  await expect(row(results(page), "c")).toBeFocused();
  // The last one: the row before it.
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("0");
  await expect(found(page)).toHaveText(["c"]);
  await expect(row(results(page), "c")).toBeFocused();
});

test("Enter in the picker ticks the tag typed or creates it, and never unticks or takes another", async ({ freshPage: page }) => {
  await openApp(page);
  await addTask(page, "Other", { tags: ["phone", "Home"] });
  await addTask(page, "Task", { tags: ["errand"] });
  await row(card(page), "Task").click();
  await page.getByRole("button", { name: "Add tags" }).click();
  const box = picker(page).getByRole("combobox", { name: "Search tags" });
  const enter = async (text: string) => {
    await box.fill(text);
    await page.keyboard.press("Enter");
    await expect(box).toHaveValue("");
  };
  await enter("errand"); // stays ticked
  await enter("pho"); // not phone
  await enter("home"); // not Home
  await enter("two words "); // no "-" at the end
  await box.fill("phon");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await expect(box).toHaveValue("");
  await page.keyboard.press("Escape");
  await expect(editorTags(page)).toHaveText(["#errand", "#home", "#pho", "#phone", "#two-words"]);
});

test("the picker offers a tag Velvet wouldn't write only on a task that has it", async ({ freshPage: page }) => {
  await openApp(page);
  await addTask(page, "Task", { tags: ["fine"] });
  await importTask(page, "Imported", { tags: ["TODO", "1st"] });
  await row(card(page), "Task").click();
  await page.getByRole("button", { name: "Add tags" }).click();
  const box = picker(page).getByRole("combobox", { name: "Search tags" });
  await expect(options(page)).toHaveText(["#fine"]);
  await box.fill("TODO");
  await expect(picker(page).getByRole("status")).toContainText("all capitals");
  await expect(options(page)).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(title(page)).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("task-editor")).toHaveCount(0);

  await row(card(page), "Imported").click();
  await page.getByRole("button", { name: "Remove tag TODO" }).click();
  await page.getByRole("button", { name: "Add tags" }).click();
  await expect(options(page)).toHaveText(["#1st", "#fine", "#TODO"]);
  await options(page).filter({ hasText: "#TODO" }).click();
  await page.keyboard.press("Escape");
  await expect(title(page)).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("task-editor")).toHaveCount(0);
  expect((await stored(page, "Imported"))!.tags).toEqual(["1st", "TODO"]);
});

test("a click on a tag stays when the open editor can't be saved", async ({ freshPage: page }) => {
  await openApp(page);
  const id = await addTask(page, "Task", { tags: ["phone"], starred: true });
  await addTask(page, "Other", { tags: ["town"], starred: true });
  await page.getByRole("navigation", { name: "Sidebar" }).getByRole("link", { name: "Starred" }).click();
  await row(card(page, "Starred"), "Task").click();
  await title(page).fill("Typed");
  await page.getByRole("button", { name: "Today", exact: true }).click();
  await page.getByRole("button", { name: "Repeat", exact: true }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Done" }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  // A task with a deadline can't repeat, so the save is refused.
  await exec(page, { UpdateTask: { id, patch: { deadline: "2031-05-06" } } });
  // The editor's own, and another row's: its click leaves the editor too.
  for (const name of ["Tag phone", "Tag town"]) {
    await page.getByTestId("list-card").getByRole("button", { name, exact: true }).click();
    await expect(page.getByTestId("snackbar")).toContainText("deadline");
    await page.waitForTimeout(300);
    await expect(page).toHaveURL(/\/starred\?test=1$/);
    await expect(title(page)).toHaveValue("Typed");
  }
});

test("an editor whose task was deleted elsewhere says so when it is left, and goes", async ({ freshPage: page }) => {
  await openApp(page);
  await addTask(page, "Other", { when: { AllDay: "2031-05-06" }, starred: true, tags: ["town"] });
  const sidebar = page.getByRole("navigation", { name: "Sidebar" });
  const gone = page.getByTestId("snackbar").filter({ hasText: "This task no longer exists." });
  const editor = page.getByTestId("task-editor");
  /** Opens the task's editor in `name`, types, and deletes the task. */
  const openAndDelete = async (name: string) => {
    const id = await addTask(page, "Task", { when: { AllDay: "2031-05-06" }, starred: true, tags: ["phone"] });
    if (name === "Search results") {
      await page.keyboard.press("Control+f");
      await field(page).fill("task");
    } else await sidebar.getByRole("link", { name }).click();
    await row(card(page, name), "Task").click();
    await title(page).fill("Typed");
    await exec(page, { DeleteTask: { id } });
    await expect(card(page, name).getByTestId("task-title")).toHaveText(name === "Search results" ? [] : ["Other"]);
    await expect(title(page)).toHaveValue("Typed");
  };

  await openAndDelete("Search results");
  await page.keyboard.press("Escape");
  await expect(gone).toBeVisible();
  await expect(editor).toHaveCount(0);
  await expect(page).toHaveURL(/\/search/);
  await page.keyboard.press("Escape");
  await expect(page).not.toHaveURL(/\/search/);

  await openAndDelete("Agenda");
  await card(page, "Agenda").getByTestId("card-title").click();
  await expect(gone).toBeVisible();
  await expect(editor).toHaveCount(0);

  await openAndDelete("Starred");
  await editor.getByRole("button", { name: "Tag phone", exact: true }).click();
  await expect(gone).toBeVisible();
  await expect(editor).toHaveCount(0);
  await expect(page).toHaveURL(/tag=phone$/);
});

test("Undo of a tag's change reaches an editor opened after it, and what was ticked there", async ({ freshPage: page }) => {
  await openApp(page);
  await addTask(page, "Task", { tags: ["home"] });
  await addTask(page, "Bare");
  const rename = async () => {
    await page.getByRole("navigation", { name: "Sidebar" }).getByRole("button", { name: "Edit tags" }).click();
    await editTags(page).getByRole("button", { name: "Rename home" }).click();
    await page.keyboard.press("Control+a");
    await page.keyboard.type("house");
    await page.keyboard.press("Enter");
    await expect(editTags(page).getByTestId("tag-row")).toHaveText([/#house/]);
    await editTags(page).getByRole("button", { name: "Close" }).click();
    await expect(editTags(page)).toHaveCount(0);
  };
  await rename();
  await row(card(page), "Task").getByTestId("task-title").click();
  await expect(editorTags(page)).toHaveText(["#house"]);
  await undo(page);
  await expect(editorTags(page)).toHaveText(["#home"]);
  await page.getByRole("button", { name: "Remove tag home" }).click();
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("task-editor")).toHaveCount(0);
  expect((await stored(page, "Task"))!.tags).toEqual([]);

  await exec(page, { UpdateTask: { id: (await stored(page, "Task"))!.id, patch: { add_tags: ["home"] } } });
  await rename();
  await row(card(page), "Bare").click();
  await page.getByRole("button", { name: "Add tags" }).click();
  await options(page).filter({ hasText: "#house" }).click();
  await undo(page);
  await page.keyboard.press("Escape");
  await expect(editorTags(page)).toHaveText(["#home"]);
  await title(page).focus();
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("task-editor")).toHaveCount(0);
  expect((await stored(page, "Bare"))!.tags).toEqual(["home"]);
});

test("an open editor's tags follow another device's change, with what was ticked and unticked kept", async ({ freshPage: page }) => {
  await openApp(page);
  const id = await addTask(page, "Task", { tags: ["a", "b", "c"] });
  await addTask(page, "Other", { tags: ["d"] });
  // In search the change also takes the task out of the results.
  await page.goto("/search?test=1&tag=b");
  await row(results(page), "Task").click();
  await page.getByRole("button", { name: "Remove tag a" }).click();
  await page.getByRole("button", { name: "Add tags" }).click();
  await options(page).filter({ hasText: "#d" }).click();
  await page.keyboard.press("Escape");
  await expect(title(page)).toBeFocused();
  await exec(page, { UpdateTask: { id, patch: { remove_tags: ["b"], add_tags: ["e"] } } });
  await expect(editorTags(page)).toHaveText(["#c", "#d", "#e"]);
  await page.getByRole("button", { name: "Remove tag e" }).click();
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("task-editor")).toHaveCount(0);
  expect((await stored(page, "Task"))!.tags).toEqual(["c", "d"]);
});

test("the questions of Edit tags keep their text while they fade out", async ({ freshPage: page }) => {
  await openApp(page);
  await addTask(page, "Task", { tags: ["home", "phone"] });
  await page.evaluate(() => {
    const seen: string[] = [];
    Object.assign(window, { seen });
    new MutationObserver(() => seen.push(document.body.textContent ?? "")).observe(document.body, { subtree: true, childList: true, characterData: true });
  });
  await page.getByRole("navigation", { name: "Sidebar" }).getByRole("button", { name: "Edit tags" }).click();
  await editTags(page).getByRole("button", { name: "Rename home" }).click();
  await page.keyboard.press("Control+a");
  await page.keyboard.type("phone");
  await page.keyboard.press("Enter");
  await page.getByRole("dialog", { name: "Merge into #phone?" }).getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByText(/^Merge into/)).toHaveCount(0);
  await editTags(page).getByRole("button", { name: "Delete phone" }).click();
  await page.getByRole("dialog", { name: /^Remove #phone/ }).getByRole("button", { name: "Remove" }).click();
  await expect(page.getByText(/^Remove #/)).toHaveCount(0);
  const seen = await page.evaluate(() => (window as unknown as { seen: string[] }).seen);
  expect(seen.some((t) => t.includes("Merge into #phone?"))).toBe(true);
  expect(seen.filter((t) => t.includes("undefined"))).toEqual([]);
});

test("a tag renamed with a space typed last has no - at its end", async ({ freshPage: page }) => {
  await openApp(page);
  await addTask(page, "Task", { tags: ["home"] });
  await page.getByRole("navigation", { name: "Sidebar" }).getByRole("button", { name: "Edit tags" }).click();
  await editTags(page).getByRole("button", { name: "Rename home" }).click();
  await page.keyboard.press("Control+a");
  await page.keyboard.type("the house ");
  await page.keyboard.press("Enter");
  await expect(editTags(page).getByTestId("tag-row")).toHaveText([/#the-house\s*1/]);
});

test("priorities of the user's own named as Velvet's, or as something every object has, stand on their own", async ({ freshPage: page }) => {
  const errors: string[] = [];
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  page.on("pageerror", (e) => errors.push(e.message));
  await openApp(page);
  const own = ["High", "None", "null", "constructor", "toString"];
  for (const p of own) await importTask(page, `own ${p}`, { priority: p });
  await exec(page, { SetListSort: { list: "MyTasks", sort: "Priority" } });
  await addTask(page, "real", { priority: "H" });
  await addTask(page, "without");
  await expect(card(page).getByTestId("date-heading")).toHaveText(["High", "constructor", "High", "None", "null", "toString", "No priority"]);
  const choice = page.getByRole("group", { name: "Priority" });
  const grey = "rgb(68, 71, 70)";
  for (const p of own) {
    const r = row(card(page), `own ${p}`);
    await expect(r.getByTestId("priority-chip")).toHaveCSS("color", grey);
    const menu = await openMenu(r);
    await expect(menu.getByRole("menuitemradio", { checked: true }).first()).toHaveText(new RegExp(p));
    await expect(menu.getByRole("menuitemradio", { checked: true }).first().locator(".MuiListItemIcon-root")).toHaveCSS("color", "rgba(0, 0, 0, 0.54)");
    await page.keyboard.press("Escape");
    await r.click();
    await expect(choice.getByRole("button")).toHaveText(["None", "Low", "Medium", "High", p]);
    const pressed = choice.locator("[aria-pressed=true]");
    await expect(pressed).toHaveCount(1);
    await expect(pressed).toHaveText(p);
    await expect(pressed).toHaveCSS("color", grey);
    // Another is picked: this one goes, and the four stay as they are.
    await choice.getByRole("button", { name: "Low" }).click();
    await expect(choice.getByRole("button")).toHaveText(["None", "Low", "Medium", "High"]);
    await choice.getByRole("button", { name: "High" }).click();
    await expect(pressed).toHaveText("High");
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("task-editor")).toHaveCount(0);
    expect((await stored(page, `own ${p}`))!.priority).toBe("H");
  }
  expect(errors).toEqual([]);
});

test("Undo in Edit tags can be reached with the keyboard", async ({ freshPage: page }) => {
  await openApp(page);
  await addTask(page, "Task", { tags: ["errand"] });
  await page.getByRole("button", { name: "Edit tags" }).click();
  const dialog = page.getByRole("dialog", { name: "Edit tags" });
  await dialog.getByRole("button", { name: /Delete/ }).first().click();
  await page.getByRole("dialog").last().getByRole("button", { name: /^(Delete|Remove)$/ }).click();
  await expect(page.getByTestId("snackbar")).toBeVisible();
  const undo = page.getByRole("button", { name: "Undo" });
  await expect(undo).toHaveCount(1, { timeout: 1000 }); // by role: not aria-hidden
  let reached = false;
  for (let i = 0; i < 12 && !reached; i++) {
    await page.keyboard.press("Tab");
    reached = await undo.evaluate((el) => el === document.activeElement);
  }
  expect(reached).toBe(true);
});
