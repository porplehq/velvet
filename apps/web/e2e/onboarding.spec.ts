// The welcome screen and the sign-in flows, through the UI: create an account, sign in, set up with a code.
import { randomBytes, randomUUID } from "node:crypto";
import type { Page } from "@playwright/test";
import type { Command } from "../src/core/generated/Command";
import type { AccountState, DeviceMode, SyncState } from "../src/engine/rpc";
import { TEST_PASSWORD, expect, freePort, openApp, pairCode, agree, link, routeSync, signUp, spawnVelvetServer, test } from "./fixtures";

const welcome = (page: Page) => page.getByRole("heading", { name: "Welcome to Velvet" });
const account = (page: Page) => page.evaluate(() => window.__velvet!.call<AccountState>({ op: "account" }));
const deviceMode = (page: Page) => page.evaluate(() => window.__velvet!.call<DeviceMode>({ op: "deviceMode" }));
const board = (page: Page) => page.getByTestId("list-card").first();
const taskTitle = (page: Page, text: string) => page.getByTestId("task-title").filter({ hasText: text });
const newEmail = () => `t-${randomUUID()}@example.test`;

const add = (page: Page, title: string) => {
  const command: Command = { AddTask: { list: "MyTasks", parent: null, title, details: "", when: null, deadline: null, starred: false, repeat: null } };
  return page.evaluate((c) => window.__velvet!.call({ op: "exec", command: c }), command);
};
const sync = (page: Page) => page.evaluate(() => window.__velvet!.call<SyncState>({ op: "sync" }));
/** The account's 24 words, as Settings shows them after the password. */
const wordsOf = (page: Page, password: string) =>
  page.evaluate((p) => window.__velvet!.call<{ words: string; raw: string }>({ op: "showKey", password: p }), password).then((k) => k.words);

/** A second browser (its own storage) at the welcome screen. */
async function secondBrowser(page: Page): Promise<Page> {
  const b = await (await page.context().browser()!.newContext()).newPage();
  b.on("pageerror", (e) => console.log("[pageerror]", e.message));
  await openApp(b, { paired: false });
  return b;
}

/** A browser signed up with a synced task "From A"; returns its credentials. */
async function accountWithTask(page: Page): Promise<{ email: string; password: string }> {
  await openApp(page, { paired: false });
  const creds = await signUp(page);
  await add(page, "From A");
  expect((await sync(page)).status).toBe("idle");
  return creds;
}

async function fillCreate(page: Page, email: string, password: string) {
  await page.getByRole("textbox", { name: "Email" }).fill(email);
  await page.getByLabel("Password", { exact: true }).fill(password);
  await page.getByLabel("Repeat password").fill(password);
}

/** Welcome → Create account, filled and submitted; waits for the words. */
async function createAccount(page: Page, email: string, password = TEST_PASSWORD) {
  await page.getByRole("button", { name: "Create account" }).click();
  await fillCreate(page, email, password);
  await page.getByRole("button", { name: "Create account" }).click();
  await expect(page.getByRole("list", { name: "Your 24 words" }).getByRole("listitem")).toHaveCount(24);
}

/** Welcome → Sign in, filled and submitted. */
async function signIn(page: Page, email: string, password = TEST_PASSWORD) {
  await page.getByRole("button", { name: "Sign in" }).click();
  await page.getByRole("textbox", { name: "Email" }).fill(email);
  await page.getByLabel("Password", { exact: true }).fill(password);
  await page.getByRole("button", { name: "Sign in" }).click();
}

/** The words step: tick the box and go on. */
async function confirmWords(page: Page) {
  await page.getByRole("checkbox", { name: "I've saved them" }).check();
  await page.getByRole("button", { name: "Continue" }).click();
}

const shownWords = (page: Page) => page.getByRole("list", { name: "Your 24 words" }).getByRole("listitem").allTextContents();

test("welcome offers create, sign in, code and local only", async ({ freshPage: page }) => {
  await openApp(page, { paired: false });
  await expect(welcome(page)).toBeVisible();
  await expect(page.getByText("Sign in to sync your tasks across devices, or use Velvet on this device only.")).toBeVisible();
  await expect(page.getByText("Your tasks stay in this browser.")).toBeVisible();
  for (const name of ["Create account", "Sign in", "Set up with a code", "Use on this device only"]) {
    await expect(page.getByRole("button", { name, exact: true })).toBeVisible();
  }
  await expect(page.getByTestId("list-card")).toHaveCount(0);
});

for (const signup of ["open", "closed"] as const) {
  test(`the welcome buttons stay put when the server answers that signup is ${signup}`, async ({ freshPage: page }) => {
    const server = await spawnVelvetServer(await freePort(), { SIGNUP: signup });
    try {
      let answer = () => {};
      const asked = new Promise<void>((resolve) => (answer = resolve));
      await routeSync(page, server.url);
      await page.route("**/sync/**", async (route) => {
        await asked;
        await route.fallback();
      });
      await openApp(page, { paired: false });
      const local = page.getByRole("button", { name: "Use on this device only" });
      await expect(local).toBeEnabled();
      await page.evaluate(() => document.fonts.ready.then(() => undefined));
      const before = await local.boundingBox();
      await expect(page.getByRole("button", { name: "Create account" })).toHaveCount(0);
      answer();
      if (signup === "open") await expect(page.getByRole("button", { name: "Create account" })).toBeVisible();
      else await expect(page.getByText("This server isn't taking new accounts.")).toBeVisible();
      expect(await local.boundingBox()).toEqual(before);
    } finally {
      await page.close();
      await server.stop();
    }
  });
}

test("create account shows the words and needs the checkbox", async ({ freshPage: page }) => {
  await openApp(page, { paired: false });
  const email = newEmail();
  await createAccount(page, email);
  await expect(page.getByText("Save these in your password manager. Without them, nobody can recover your tasks.")).toBeVisible();
  await expect(page.getByRole("button", { name: "Copy" })).toBeVisible();
  const cont = page.getByRole("button", { name: "Continue" });
  await expect(cont).toBeDisabled();
  // Showing the words stores nothing.
  expect(await account(page)).toBeNull();
  const shown = (await shownWords(page)).map((w) => w.replace(/^\d+\.\s*/, ""));
  expect(shown).toHaveLength(24);
  await confirmWords(page);
  await expect(board(page)).toBeVisible();
  expect(await account(page)).toMatchObject({ email, signedIn: true });
  // The stored key is the one shown.
  expect(await wordsOf(page, TEST_PASSWORD)).toBe(shown.join(" "));
});

test("the strength meter warns about a weak password and still allows it", async ({ freshPage: page }) => {
  await openApp(page, { paired: false });
  await page.getByRole("button", { name: "Create account" }).click();
  await fillCreate(page, newEmail(), "password1");
  await expect(page.getByText("Weak", { exact: true })).toBeVisible();
  await expect(page.getByTestId("strength-warning")).not.toBeEmpty();
  const submit = page.getByRole("button", { name: "Create account" });
  await expect(submit).toBeEnabled();
  await submit.click();
  await expect(page.getByRole("list", { name: "Your 24 words" })).toBeVisible();
});

test("the strength meter loads only on a password screen", async ({ freshPage: page }) => {
  // Playwright sees a dedicated worker's requests, not a SharedWorker's, so the engine runs as a dedicated worker here
  // (the strength tests above load the meter in the SharedWorker). The engine's own wasm shows the requests are seen.
  await page.addInitScript(() => {
    delete (window as unknown as { SharedWorker?: unknown }).SharedWorker;
  });
  const wasm: string[] = [];
  page.context().on("request", (r) => {
    if (r.url().endsWith(".wasm")) wasm.push(new URL(r.url()).pathname);
  });
  const strength = () => wasm.filter((p) => p.includes("velvet_strength"));
  await openApp(page, { paired: false });
  await expect(welcome(page)).toBeVisible();
  await page.getByRole("button", { name: "Use on this device only" }).click();
  await expect(board(page)).toBeVisible();
  expect(wasm.filter((p) => p.includes("velvet_wasm"))).toHaveLength(1);
  expect(strength()).toEqual([]);

  await page.getByRole("button", { name: "Settings" }).click();
  const dialog = page.getByRole("dialog", { name: "Settings" });
  await dialog.getByRole("button", { name: "Turn on sync" }).click();
  await dialog.getByRole("button", { name: "Create account" }).click();
  const password = dialog.getByLabel("Password", { exact: true });
  await password.fill("password1");
  await expect(dialog.getByText("Weak", { exact: true })).toBeVisible();
  await password.fill("vX9#qL2!mZ7$wR4@tK8%");
  await expect(dialog.getByText(/^(Good|Strong)$/)).toBeVisible();
  // Loaded once, on the first score.
  expect(strength()).toHaveLength(1);
});

test("under 8 characters can't submit", async ({ freshPage: page }) => {
  await openApp(page, { paired: false });
  await page.getByRole("button", { name: "Create account" }).click();
  await fillCreate(page, newEmail(), "abc1234");
  await expect(page.getByText("At least 8 characters.")).toBeVisible();
  await expect(page.getByRole("button", { name: "Create account" })).toBeDisabled();
  await page.getByLabel("Password", { exact: true }).fill("abc12345");
  await expect(page.getByText("At least 8 characters.")).toHaveCount(0);
  // Not the same yet: said once the field is left.
  const create = page.getByRole("button", { name: "Create account" });
  const differ = page.getByText("The passwords don't match.");
  await expect(create).toBeDisabled();
  await expect(differ).toBeVisible();
  await page.getByLabel("Repeat password").fill("abc123");
  await expect(differ).toHaveCount(0);
  await page.getByLabel("Email").focus();
  await expect(differ).toBeVisible();
  await expect(create).toBeDisabled();
  await page.getByLabel("Repeat password").fill("abc12345");
  await expect(differ).toHaveCount(0);
  await expect(create).toBeEnabled();
});

test("key field is masked until Show key", async ({ freshPage: a }) => {
  const { email, password } = await accountWithTask(a);
  const words = await wordsOf(a, password);
  const b = await secondBrowser(a);
  try {
    await signIn(b, email, password);
    const field = b.locator("input, textarea").and(b.getByLabel("Encryption key"));
    await expect(field).toHaveAttribute("type", "password");
    await b.getByRole("button", { name: "Show key" }).click();
    await expect(field).toHaveAttribute("type", "text");
    await b.getByRole("button", { name: "Hide key" }).click();
    await expect(field).toHaveAttribute("type", "password");
    await field.fill(words);
    await b.getByRole("button", { name: "Continue" }).click();
    await expect(taskTitle(b, "From A")).toBeVisible({ timeout: 15_000 });
  } finally {
    await b.context().close();
  }
});

test("a key pasted one word per line keeps its word breaks and signs in", async ({ freshPage: a, browserName }) => {
  // Firefox leaves clipboardData empty on a synthetic paste event, so this can't drive the handler there.
  test.skip(browserName === "firefox", "synthetic paste carries no data in Firefox");
  const { email, password } = await accountWithTask(a);
  const words = await wordsOf(a, password);
  const b = await secondBrowser(a);
  try {
    await signIn(b, email, password);
    const field = b.locator("input, textarea").and(b.getByLabel("Encryption key"));
    await field.focus();
    await field.evaluate((el, text) => {
      const data = new DataTransfer();
      data.setData("text/plain", text);
      el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
    }, words.split(" ").join("\n"));
    await b.getByRole("button", { name: "Show key" }).click();
    await expect(field).toHaveValue(words);
    await b.getByRole("button", { name: "Continue" }).click();
    await expect(taskTitle(b, "From A")).toBeVisible({ timeout: 15_000 });
  } finally {
    await b.context().close();
  }
});

test("sign in on a second browser with the words syncs the tasks", async ({ freshPage: a }) => {
  const { email, password } = await accountWithTask(a);
  const words = await wordsOf(a, password);
  const b = await secondBrowser(a);
  try {
    await signIn(b, email, password);
    const field = b.locator("input, textarea").and(b.getByLabel("Encryption key"));
    await expect(b.getByText("Enter your encryption key: the 24 words, or the 43-character key.")).toBeVisible();
    await field.fill(words);
    await b.getByRole("button", { name: "Continue" }).click();
    await expect(taskTitle(b, "From A")).toBeVisible({ timeout: 15_000 });
    // The join's tasks show before the sign-in stores its session (last).
    await expect.poll(() => account(b)).toMatchObject({ email, signedIn: true });
  } finally {
    await b.context().close();
  }
});

test("the key step forgives formatting and explains wrong input", async ({ freshPage: a }) => {
  const { email, password } = await accountWithTask(a);
  const words = (await wordsOf(a, password)).split(" ");
  const b = await secondBrowser(a);
  try {
    await signIn(b, email, password);
    const field = b.locator("input, textarea").and(b.getByLabel("Encryption key"));
    const cont = b.getByRole("button", { name: "Continue" });
    const alert = b.getByRole("alert");
    await expect(field).toBeVisible();

    // A changed word breaks the checksum (1 in 256 changes keeps it valid: then the key is wrong, so try another).
    let saidChecksum = false;
    for (let i = 1; i < words.length && !saidChecksum; i++) {
      if (words[i] === words[0]) continue;
      await field.fill([words[i], ...words.slice(1)].join(" "));
      await cont.click();
      await expect(alert).toHaveText(/checksum|doesn't unlock/);
      saidChecksum = /checksum/.test((await alert.textContent()) ?? "");
    }
    expect(saidChecksum).toBe(true);

    await field.fill("velvettasks://pair?server=https%3A%2F%2Fexample.test%2Fsync&grant=g&key=k");
    await cont.click();
    await expect(alert).toContainText("setup code");

    // Any other key: 32 random bytes in the 43-character form.
    await field.fill(randomBytes(32).toString("base64url"));
    await cont.click();
    await expect(alert).toHaveText("This key doesn't unlock this account's tasks.");
    expect(await account(b)).toBeNull();

    // Capitals, commas and a line break between words are the same key.
    const messy = words.map((w, i) => (i % 3 === 0 ? w.toUpperCase() : w)).join(", ").replace(", ", ",\n");
    await field.fill(messy);
    await cont.click();
    await expect(taskTitle(b, "From A")).toBeVisible({ timeout: 15_000 });
  } finally {
    await b.context().close();
  }
});

test("set up with a code from another browser", async ({ freshPage: a }) => {
  await accountWithTask(a);
  const code = await pairCode(a);
  const b = await secondBrowser(a);
  try {
    await b.getByRole("button", { name: "Set up with a code" }).click();
    await expect(b.getByText("On your signed-in device, open Settings → Account and devices → Set up another device. Then paste the code here.")).toBeVisible();
    await b.getByRole("textbox", { name: "Code" }).fill(code);
    await b.getByRole("button", { name: "Continue" }).click();
    await agree(a, code, Number(await b.getByTestId("link-number").innerText()));
    await expect(taskTitle(b, "From A")).toBeVisible({ timeout: 15_000 });
    expect(await deviceMode(b)).toBe("synced");
  } finally {
    await b.context().close();
  }
});

test("a used code is refused", async ({ freshPage: a }) => {
  await accountWithTask(a);
  const b = await secondBrowser(a);
  const c = await secondBrowser(a);
  try {
    const code = await link(a, b);
    await c.getByRole("button", { name: "Set up with a code" }).click();
    await c.getByRole("textbox", { name: "Code" }).fill(code);
    await c.getByRole("button", { name: "Continue" }).click();
    await expect(c.getByRole("alert")).toContainText("Another device used this code.");
    expect(await account(c)).toBeNull();
    expect(await deviceMode(c)).toBe("welcome");
  } finally {
    await b.context().close();
    await c.context().close();
  }
});

test("sign-in with the server down stores nothing", async ({ freshPage: page }) => {
  // Its own server, which this test stops (the shared one serves the other tests).
  let server = await spawnVelvetServer(await freePort());
  let target = server.url;
  try {
    await routeSync(page, () => target);
    await openApp(page, { paired: false });
    await expect(page.getByRole("button", { name: "Create account" })).toBeVisible();
    await server.stop();

    await signIn(page, newEmail());
    await expect(page.getByRole("alert")).toHaveText("Couldn't reach that address.");
    expect(await account(page)).toBeNull();
    expect(await deviceMode(page)).toBe("welcome");

    // Back up (a new server): a retry works.
    server = await spawnVelvetServer(await freePort());
    target = server.url;
    await page.getByRole("button", { name: "Back" }).click();
    await createAccount(page, newEmail());
    await confirmWords(page);
    await expect(board(page)).toBeVisible();
  } finally {
    await server.stop();
  }
});

test("reload during the words step stores nothing", async ({ freshPage: page }) => {
  await openApp(page, { paired: false });
  const email = newEmail();
  await createAccount(page, email);
  const first = await shownWords(page);
  await page.reload();
  await page.waitForFunction(() => window.__velvet !== undefined, null, { timeout: 30_000 });
  await expect(welcome(page)).toBeVisible();
  expect(await account(page)).toBeNull();
  expect(await deviceMode(page)).toBe("welcome");

  // The account exists and has no data: signing in makes a new key and shows its words.
  await signIn(page, email);
  await expect(page.getByRole("list", { name: "Your 24 words" }).getByRole("listitem")).toHaveCount(24);
  expect(await shownWords(page)).not.toEqual(first);
  await confirmWords(page);
  await expect(board(page)).toBeVisible();
  expect(await account(page)).toMatchObject({ email, signedIn: true });
});

test("use on this device only opens the board", async ({ freshPage: page }) => {
  await openApp(page, { paired: false });
  await page.getByRole("button", { name: "Use on this device only" }).click();
  await expect(board(page)).toBeVisible();
  expect(await account(page)).toBeNull();
  expect(await deviceMode(page)).toBe("local");
  await page.reload();
  await expect(board(page)).toBeVisible();
});

// ---- a browser with tasks of its own signs in to an account that has tasks (the join question) ----

// Playwright sees the requests of the page and of a dedicated worker, not of a SharedWorker.
const noShared = () => {
  delete (window as unknown as { SharedWorker?: unknown }).SharedWorker;
};
const exactTitle = (page: Page, text: string) => page.getByTestId("task-title").filter({ hasText: new RegExp(`^${text}$`) });

/** A second browser, local only, holding one task. */
async function localBrowser(page: Page, task: string, opts: { noShared?: boolean } = {}): Promise<Page> {
  const b = await (await page.context().browser()!.newContext()).newPage();
  b.on("pageerror", (e) => console.log("[pageerror]", e.message));
  if (opts.noShared) await b.addInitScript(noShared);
  await openApp(b, { paired: false });
  await b.getByRole("button", { name: "Use on this device only" }).click();
  await expect(board(b)).toBeVisible();
  await add(b, task);
  await expect(exactTitle(b, task)).toBeVisible();
  return b;
}

/** Settings → Turn on sync → Sign in, then the account's words at the key step. Returns the Settings dialog. */
async function signInFromSettings(b: Page, email: string, words: string) {
  await b.getByRole("button", { name: "Settings" }).click();
  const dialog = b.getByRole("dialog", { name: "Settings" });
  await dialog.getByRole("button", { name: "Turn on sync" }).click();
  await dialog.getByRole("button", { name: "Sign in" }).click();
  await dialog.getByRole("textbox", { name: "Email" }).fill(email);
  await dialog.getByLabel("Password", { exact: true }).fill(TEST_PASSWORD);
  await dialog.getByRole("button", { name: "Sign in" }).click();
  await dialog.locator("input, textarea").and(dialog.getByLabel("Encryption key")).fill(words);
  await dialog.getByRole("button", { name: "Continue" }).click();
  return dialog;
}

const question = (page: Page) => page.getByRole("dialog", { name: "This account already has tasks. What should happen to the tasks on this device?" });

test("local only makes no sync requests", async ({ freshPage: page }) => {
  await page.addInitScript(noShared);
  await openApp(page, { paired: false });
  await page.getByRole("button", { name: "Use on this device only" }).click();
  await expect(board(page)).toBeVisible();
  await add(page, "Only here");
  // From the choice on (the welcome screen asks the server what it offers before that).
  const requests: string[] = [];
  page.on("request", (r) => requests.push(r.url()));
  await page.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
  await page.evaluate(() => window.__velvet!.call({ op: "poke", reason: "focus" }));
  await page.evaluate(() => window.__velvet!.call({ op: "sync" }));
  await add(page, "Another one");
  // The worker's 60 s timer: page.clock cannot reach it, so the e2e-only `testTick` runs its callback once.
  await page.evaluate(() => window.__velvet!.call({ op: "testTick" }));
  await page.reload();
  await expect(exactTitle(page, "Only here")).toBeVisible();
  expect(requests.filter((u) => u.includes("/sync"))).toEqual([]);
  await expect(page.getByRole("button", { name: /sync/i })).toHaveCount(0);
  expect(await deviceMode(page)).toBe("local");
});

test("the timer's tick syncs a signed-in page exactly once", async ({ freshPage: page }) => {
  await page.addInitScript(noShared);
  await openApp(page, { paired: false });
  await signUp(page);
  await expect(board(page)).toBeVisible();
  expect((await sync(page)).status).toBe("idle");
  // Worker request events arrive on their own channel, in the order the worker made them. A sync of our own, waited for
  // by its request event, is a barrier: when it shows, every request made before it (the sign-in's) has shown too.
  const requests: string[] = [];
  page.on("request", (r) => requests.push(r.url()));
  const synced = () => requests.filter((u) => u.includes("/sync")).length;
  const barrier = async () => {
    const seen = page.waitForRequest((r) => r.url().includes("/sync"));
    await sync(page);
    await seen;
  };
  await barrier();
  const before = synced();
  // The tick resolves after its sync has finished, so the request is already made; its event may still be on the way.
  const tickRequest = page.waitForRequest((r) => r.url().includes("/sync"));
  await page.evaluate(() => window.__velvet!.call({ op: "testTick" }));
  await tickRequest;
  expect(synced()).toBe(before + 1);
  // Nothing else came from the tick: a second barrier sync adds exactly its own request.
  await barrier();
  expect(synced()).toBe(before + 2);
});

test("join with data on both sides asks, and merge keeps both", async ({ freshPage: a }) => {
  const { email, password } = await accountWithTask(a);
  const words = await wordsOf(a, password);
  const b = await localBrowser(a, "Task B");
  try {
    await signInFromSettings(b, email, words);
    const q = question(b);
    await expect(q).toBeVisible();
    await expect(q.getByText("Keep both. Lists with the same name are combined.")).toBeVisible();
    await expect(q.getByText("Remove this device's tasks and use the ones from the server.")).toBeVisible();
    // This browser never synced: there are no changes of its own to add onto the account's.
    await expect(q.getByRole("radio", { name: /^Add this device's changes/ })).toHaveCount(0);
    await expect(q.getByRole("radio", { name: /^Merge/ })).toBeChecked();
    await q.getByRole("button", { name: "Continue" }).click();
    await expect(exactTitle(b, "From A")).toBeVisible({ timeout: 15_000 });
    await expect(exactTitle(b, "Task B")).toBeVisible();
    expect(await deviceMode(b)).toBe("synced");
    // And the account has both.
    await sync(b);
    await sync(a);
    await expect(exactTitle(a, "Task B")).toBeVisible();
  } finally {
    await b.context().close();
  }
});

test("join: keep the server's tasks", async ({ freshPage: a }) => {
  const { email, password } = await accountWithTask(a);
  const words = await wordsOf(a, password);
  const b = await localBrowser(a, "Task B");
  try {
    await signInFromSettings(b, email, words);
    const q = question(b);
    await q.getByRole("radio", { name: /^Keep the server's tasks/ }).check();
    await q.getByRole("button", { name: "Continue" }).click();
    await expect(exactTitle(b, "From A")).toBeVisible({ timeout: 15_000 });
    await expect(exactTitle(b, "Task B")).toHaveCount(0);
    // The join's tasks show before the sign-in stores its session (last).
    await expect.poll(() => account(b)).toMatchObject({ email, signedIn: true });
  } finally {
    await b.context().close();
  }
});

test("join: cancel stores nothing and the device stays local", async ({ freshPage: a }) => {
  const { email, password } = await accountWithTask(a);
  const words = await wordsOf(a, password);
  const b = await localBrowser(a, "Task B");
  try {
    const dialog = await signInFromSettings(b, email, words);
    const q = question(b);
    await q.getByRole("button", { name: "Cancel" }).click();
    await expect(q).toBeHidden();
    expect(await deviceMode(b)).toBe("local");
    expect(await account(b)).toBeNull();
    await dialog.getByRole("button", { name: "Close" }).click();
    await expect(exactTitle(b, "Task B")).toBeVisible();
    await expect(exactTitle(b, "From A")).toHaveCount(0);
  } finally {
    await b.context().close();
  }
});

test("a failed join shows the error and a retry succeeds", async ({ freshPage: a }) => {
  const { email, password } = await accountWithTask(a);
  const words = await wordsOf(a, password);
  // A dedicated engine worker, whose requests Playwright can fail.
  const b = await localBrowser(a, "Task B", { noShared: true });
  try {
    const dialog = await signInFromSettings(b, email, words);
    const q = question(b);
    await q.getByRole("radio", { name: /^Keep the server's tasks/ }).check();
    // The join's first request through the session fails as a lost network does.
    let failed = false;
    await b.context().route("**/sync/s/**", async (route) => {
      if (failed) return route.fallback();
      failed = true;
      await route.abort("connectionrefused");
    });
    await q.getByRole("button", { name: "Continue" }).click();
    await expect(dialog.getByRole("alert")).toBeVisible({ timeout: 15_000 });
    expect(failed).toBe(true);
    expect(await deviceMode(b)).toBe("local");
    expect(await account(b)).toBeNull();
    await expect(exactTitle(b, "Task B")).toBeVisible();
    // Sign in again: the same steps, and this time the join goes through.
    await dialog.getByRole("button", { name: "Sign in" }).click();
    await dialog.locator("input, textarea").and(dialog.getByLabel("Encryption key")).fill(words);
    await dialog.getByRole("button", { name: "Continue" }).click();
    await q.getByRole("radio", { name: /^Keep the server's tasks/ }).check();
    await q.getByRole("button", { name: "Continue" }).click();
    await expect(dialog.getByText(`Signed in as ${email}`, { exact: false })).toBeVisible({ timeout: 15_000 });
    await dialog.getByRole("button", { name: "Close" }).click();
    await expect(exactTitle(b, "From A")).toBeVisible();
    await expect(exactTitle(b, "Task B")).toHaveCount(0);
  } finally {
    await b.context().close();
  }
});

test("signing in to a second account asks about this device's tasks", async ({ freshPage: a }) => {
  const first = await accountWithTask(a);
  // A second account, made in another browser; it holds no tasks.
  const b = await secondBrowser(a);
  try {
    const second = await signUp(b);
    // Sign out of the first account, keeping this device's tasks.
    await a.evaluate(() => window.__velvet!.call({ op: "signOut", removeData: false }));
    await expect(exactTitle(a, "From A")).toBeVisible();
    await a.getByRole("button", { name: "Settings" }).click();
    const settings = a.getByRole("dialog", { name: "Settings" });
    await settings.getByRole("button", { name: "Sign in" }).click();
    await settings.getByRole("textbox", { name: "Email" }).fill(second.email);
    await settings.getByLabel("Password", { exact: true }).fill(TEST_PASSWORD);
    await settings.getByRole("button", { name: "Sign in" }).click();
    const ask = a.getByRole("dialog", { name: "This device has tasks from another account" });
    await expect(ask).toBeVisible();
    await expect(ask.getByText(`The tasks on this device last synced with ${first.email}. What should happen to them before you sign in to ${second.email}?`)).toBeVisible();
    await expect(ask.getByRole("button", { name: `Add them to ${second.email}` })).toBeVisible();
    await expect(ask.getByRole("button", { name: "Cancel" })).toBeVisible();
    await ask.getByRole("button", { name: "Remove them from this device" }).click();
    // Asks first, with an export; Cancel goes back to the question.
    const sure = a.getByRole("dialog", { name: "Remove this device's tasks?" });
    await expect(sure.getByText("Changes that never synced are lost.", { exact: false })).toBeVisible();
    await expect(sure.getByRole("button", { name: "Export" })).toBeVisible();
    await sure.getByRole("button", { name: "Cancel" }).click();
    await expect(sure).toBeHidden();
    await ask.getByRole("button", { name: "Remove them from this device" }).click();
    await sure.getByRole("button", { name: "Remove tasks" }).click();
    // The key step comes next; nothing is cleared until the key is verified.
    await settings.locator("input, textarea").and(settings.getByLabel("Encryption key")).fill(await wordsOf(b, second.password));
    await settings.getByRole("button", { name: "Continue" }).click();
    await expect.poll(() => account(a)).toMatchObject({ email: second.email, signedIn: true });
    await expect(exactTitle(a, "From A")).toHaveCount(0);
  } finally {
    await b.context().close();
  }
});

test("adding this device's tasks to a second account that has some keeps both", async ({ freshPage: a }) => {
  await accountWithTask(a);
  const b = await secondBrowser(a);
  try {
    const second = await signUp(b);
    await add(b, "From B");
    await sync(b);
    await a.evaluate(() => window.__velvet!.call({ op: "signOut", removeData: false }));
    await a.getByRole("button", { name: "Settings" }).click();
    const settings = a.getByRole("dialog", { name: "Settings" });
    await settings.getByRole("button", { name: "Sign in" }).click();
    await settings.getByRole("textbox", { name: "Email" }).fill(second.email);
    await settings.getByLabel("Password", { exact: true }).fill(TEST_PASSWORD);
    await settings.getByRole("button", { name: "Sign in" }).click();
    await a.getByRole("button", { name: `Add them to ${second.email}` }).click();
    await settings.locator("input, textarea").and(settings.getByLabel("Encryption key")).fill(await wordsOf(b, second.password));
    await settings.getByRole("button", { name: "Continue" }).click();
    // No second question.
    await expect.poll(() => account(a)).toMatchObject({ email: second.email, signedIn: true });
    await sync(b);
    for (const page of [a, b]) for (const title of ["From A", "From B"]) await expect(exactTitle(page, title)).toBeVisible();
  } finally {
    await b.context().close();
  }
});

test("a long first download says that it is still at work", async ({ freshPage: a }) => {
  await accountWithTask(a);
  const code = await pairCode(a);
  // A dedicated engine worker, whose requests Playwright can hold.
  const b = await (await a.context().browser()!.newContext()).newPage();
  await b.addInitScript(noShared);
  await openApp(b, { paired: false });
  let release = () => {};
  const held = new Promise<void>((r) => (release = r));
  await b.context().route("**/sync/s/**", async (route) => {
    await held;
    await route.continue();
  });
  await b.getByRole("button", { name: "Set up with a code" }).click();
  await b.getByLabel("Code").fill(code);
  await b.getByRole("button", { name: "Continue" }).click();
  await agree(a, code, Number(await b.getByTestId("link-number").innerText()));
  const status = b.getByRole("status").filter({ hasText: "Setting up this device…" });
  await expect(status).toBeVisible();
  await expect(status).not.toContainText("Still working");
  await expect(status).toContainText("Still working", { timeout: 10_000 });
  release();
  await expect(taskTitle(b, "From A")).toBeVisible();
  await b.context().close();
});
