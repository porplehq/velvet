import type { Page } from "@playwright/test";
import { expect, openApp, test } from "./fixtures";

const sidebar = (page: Page) => page.getByRole("navigation", { name: "Sidebar" });
const menu = (page: Page) => page.getByRole("button", { name: "Main menu" });
const cards = (page: Page) => page.getByTestId("list-card");

test.beforeEach(async ({ freshPage: page }) => {
  await page.setViewportSize({ width: 390, height: 800 });
  await openApp(page);
  await page.evaluate(() => window.__velvet!.call({ op: "exec", command: { CreateList: { name: "Errands" } } }));
  await expect(cards(page)).toHaveCount(2);
});

test("a phone's sidebar lies over the tasks, closed until the menu button opens it", async ({ freshPage: page }) => {
  await expect(sidebar(page)).toHaveCount(0);
  const before = (await cards(page).first().boundingBox())!;
  await menu(page).click();
  await expect(sidebar(page)).toBeVisible();
  expect((await cards(page).first().boundingBox())!).toEqual(before);
  await expect(page.getByRole("dialog", { name: "Main menu" })).toBeVisible();
  // Beside it.
  await page.mouse.click(370, 400);
  await expect(sidebar(page)).toHaveCount(0);
  // Not kept open or closed: the window made wide has its own.
  await page.setViewportSize({ width: 1280, height: 800 });
  await expect(sidebar(page)).toBeVisible();
});

test("a choice in a phone's sidebar closes it", async ({ freshPage: page }) => {
  await menu(page).click();
  await sidebar(page).getByRole("link", { name: "All tasks" }).click(); // the page shown
  await expect(sidebar(page)).toHaveCount(0);

  // A tap on a list opens its page; its checkbox still shows or hides it, with the sidebar open.
  await menu(page).click();
  await sidebar(page).getByRole("checkbox", { name: "Errands" }).uncheck();
  await expect(sidebar(page)).toBeVisible();
  await expect(cards(page)).toHaveCount(1);
  await sidebar(page).getByText("Errands", { exact: true }).click();
  await expect(sidebar(page)).toHaveCount(0);
  await expect(page).toHaveURL(/\/list\/Errands/);
  await expect(page.getByTestId("card-title")).toHaveText("Errands");

  // Back closes it too.
  await menu(page).click();
  await expect(sidebar(page)).toBeVisible();
  await page.goBack();
  await expect(sidebar(page)).toHaveCount(0);

  await menu(page).click();
  await sidebar(page).getByRole("button", { name: "Create new list" }).click();
  await expect(sidebar(page)).toHaveCount(0);
  await page.getByLabel("Enter name").fill("Garden");
  await page.getByRole("button", { name: "Done" }).click();
  await expect(page.getByText("List created")).toBeVisible();
});

test("a phone shows one list at a time, and nothing is cut off", async ({ freshPage: page }) => {
  const [first, second] = [(await cards(page).nth(0).boundingBox())!, (await cards(page).nth(1).boundingBox())!];
  expect(first.width).toBeGreaterThan(350);
  expect(first.x).toBeGreaterThanOrEqual(0);
  // The next one's edge shows.
  expect(second.x).toBeLessThan(390);
  expect(second.x).toBeGreaterThan(360);
  // Let go between two cards, the board settles on one.
  await page.getByRole("main").evaluate((el) => el.scrollTo({ left: 250 }));
  await expect(cards(page).nth(1)).toBeInViewport({ ratio: 0.99 });

  // The narrowest phones too.
  await page.setViewportSize({ width: 320, height: 640 });
  await expect(page.getByRole("button", { name: "Settings" })).toBeInViewport({ ratio: 1 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(320);
});

test("a swipe from far down a long list reaches a short one, and each keeps its place", async ({ freshPage: page }) => {
  await page.evaluate(async () => {
    const add = (list: unknown, title: string) => window.__velvet!.call({ op: "exec", command: { AddTask: { list, parent: null, title, details: "", when: null, deadline: null, starred: false, repeat: null } } } as never);
    for (let i = 60; i > 0; i--) await add("MyTasks", `Long ${i}`);
    await add({ Named: "Errands" }, "Short 1");
  });
  const board = page.getByRole("main");
  const long = page.getByText("Long 35", { exact: true });
  await expect(cards(page).nth(1)).toContainText("Short 1");
  await page.mouse.move(150, 500);
  await expect(async () => {
    await page.mouse.wheel(0, 200);
    await expect(long).toBeInViewport({ ratio: 1, timeout: 200 });
  }).toPass();
  await page.waitForTimeout(300); // the wheel's own slide
  const y = (await long.boundingBox())!.y;

  await board.evaluate((el) => el.scrollTo({ left: 300 }));
  await expect(page.getByText("Short 1")).toBeInViewport({ ratio: 1 });
  await expect(cards(page).nth(1)).toBeInViewport({ ratio: 0.99 });
  await board.evaluate((el) => el.scrollTo({ left: 0 }));
  await expect(long).toBeInViewport({ ratio: 1 });
  expect(Math.abs((await long.boundingBox())!.y - y)).toBeLessThan(2);

  // The last rows are drawn, and can be reached.
  await expect(async () => {
    await page.mouse.wheel(0, 2000);
    await expect(page.getByText("Long 60", { exact: true })).toBeInViewport({ ratio: 1, timeout: 200 });
  }).toPass();
});
