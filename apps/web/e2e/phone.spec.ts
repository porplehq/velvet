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
