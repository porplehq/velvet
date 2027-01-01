// The billing page, on a real server with billing on. Only what needs Stripe is stood in for: the prices, and the
// addresses of its pages. Subscriptions are written to the server's database.
import { randomUUID } from "node:crypto";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import type { Page } from "@playwright/test";
import { type VelvetServer, TEST_PASSWORD, appCode, expect, freePort, openApp, routeSync, spawnVelvetServer, test } from "./fixtures";
import { type SmtpSink, startSmtpSink } from "./smtpSink";

const DAY_MS = 24 * 60 * 60 * 1000;
const STRIPE = "https://stripe.example.test/page";
const PLAN = {
  month: { amount: 299, currency: "usd" },
  year: { amount: 2999, currency: "usd" },
  trial_days: 14,
  refund_days: 14,
  countries: ["US"],
  terms: "https://example.test/terms",
  refund_policy: "https://example.test/refunds",
  support: "help@example.test",
};

let sink: SmtpSink;
let server: VelvetServer;

test.beforeEach(async () => {
  sink = await startSmtpSink();
  server = await spawnVelvetServer(await freePort(), {
    SMTP_URL: `smtp://127.0.0.1:${sink.port}`,
    SMTP_FROM: "Velvet <velvet@example.test>",
    STRIPE_KEY: "rk_test_none",
    STRIPE_WEBHOOK_SECRET: "whsec_none",
    STRIPE_PRICE_MONTH: "price_month",
    STRIPE_PRICE_YEAR: "price_year",
    SUPPORT_EMAIL: "help@example.test",
    BILLING_COUNTRIES: "US",
  });
});

test.afterEach(async () => {
  await server.stop();
  await sink.stop();
});

function accounts<T>(sql: string, ...values: (string | number)[]): T[] {
  const db = new DatabaseSync(path.join(server.dataDir, "velvet-server.sqlite3"));
  try {
    db.exec("PRAGMA busy_timeout = 5000");
    return db.prepare(sql).all(...values) as T[];
  } finally {
    db.close();
  }
}

const subscribe = (email: string, status: string, days: number, ends = 0) =>
  accounts(
    "UPDATE accounts SET stripe_status = ?, billing_interval = 'month', billing_ends = ?, trial_used = 1, paid_until_ms = ? WHERE email = ?",
    status,
    ends,
    Date.now() + days * DAY_MS,
    email,
  );

const sessions = (email: string) => accounts<{ n: number }>("SELECT COUNT(*) AS n FROM sessions s JOIN accounts a ON a.id = s.account_id WHERE a.email = ?", email)[0]!.n;

/**
 * `page` on the server, with Stripe's part stood in for; the bodies sent for its pages. `closed`: the server says it
 * takes no new people. (It does: checking a free link's code needs Stripe. The server's tests cover that.)
 */
async function open(page: Page, closed = false): Promise<{ checkout: unknown[]; portal: unknown[] }> {
  const sent = { checkout: [] as unknown[], portal: [] as unknown[] };
  await routeSync(page, server.url);
  if (closed)
    await page.route("**/account/api/info", async (r) => {
      const response = await r.fetch({ url: `${server.url}/account/api/info` });
      await r.fulfill({ response, json: { ...((await response.json()) as object), signup: "closed" } });
    });
  await page.route("**/account/api/billing/plan", (r) => r.fulfill({ json: PLAN }));
  for (const which of ["checkout", "portal"] as const)
    await page.route(`**/account/api/billing/${which}`, (r) => {
      sent[which].push(r.request().postDataJSON());
      return r.fulfill({ json: { url: STRIPE } });
    });
  await page.route(`${STRIPE}*`, (r) => r.fulfill({ contentType: "text/html", body: "<h1>Stripe</h1>" }));
  await openApp(page, { paired: false });
  return sent;
}

/** A new account with a confirmed address, signed in on `page`. */
async function confirmedAccount(page: Page): Promise<string> {
  const email = `t-${randomUUID()}@example.test`;
  await page.evaluate(
    async ([email, password]) => {
      const velvet = window.__velvet!;
      await velvet.call({ op: "signup", server: `${location.origin}/sync`, email, password, invite: null });
      await velvet.call({ op: "signInContinue", choice: "words_saved" });
    },
    [email, TEST_PASSWORD] as const,
  );
  accounts("UPDATE accounts SET email_verified = 1 WHERE email = ?", email);
  return email;
}

const go = (page: Page, hash: string) =>
  page.evaluate((hash) => {
    location.hash = hash;
  }, hash);

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });

async function liveIn(page: Page, country: string) {
  await page.getByRole("combobox", { name: "Country of residence" }).click();
  await page.getByRole("option", { name: country, exact: true }).click();
}

test("from Settings to Stripe's page: the terms, the country, and the agreement", async ({ freshPage: page }) => {
  const sent = await open(page);
  await confirmedAccount(page);
  await page.getByTestId("list-card").first().waitFor();
  await page.evaluate(() => window.__velvet!.call({ op: "sync" }));
  await page.getByRole("button", { name: "Subscribe to sync your tasks between devices." }).click();
  await button(page, "Subscribe").click();

  await expect(page.getByRole("heading", { name: "Sync your tasks across devices" })).toBeVisible();
  const pay = button(page, "Continue to payment");
  await expect(pay).toBeDisabled();
  await page.getByRole("combobox", { name: "Country of residence" }).click();
  // Where it is sold first, then the rest by name.
  await expect(page.getByRole("option")).toHaveCount(250);
  await expect(page.getByRole("option").first()).toHaveText("United States");
  await expect(page.getByRole("option").nth(1)).toHaveText("Afghanistan");
  await page.keyboard.press("Escape");
  await liveIn(page, "Canada");
  await expect(page.getByText("Unfortunately, Velvet Tasks Sync isn't available in your country yet.")).toBeVisible();
  await expect(page.getByRole("link", { name: "self-host Velvet" })).toHaveAttribute("href", /docs\/self-hosting\.md$/);
  await expect(page.getByRole("checkbox")).toHaveCount(0);
  await expect(pay).toBeDisabled();
  await liveIn(page, "United States");

  const agree = page.getByRole("checkbox");
  await expect(agree).not.toBeChecked();
  await expect(pay).toBeDisabled();
  await agree.check();
  // Another price is another agreement.
  await page.getByRole("radio", { name: "$29.99 a year (save 16%)" }).check();
  await expect(agree).not.toBeChecked();
  await page.getByRole("radio", { name: "$2.99 a month" }).check();
  await expect(agree).not.toBeChecked();
  await expect(page.getByText(/^Free for 14 days\. Then \$2\.99 on .+, and every month until you cancel\.$/)).toBeVisible();
  await agree.check();
  await pay.click();
  await page.waitForURL(STRIPE);
  expect(sent.checkout).toEqual([{ interval: "month", code: null, country: "US", consent: expect.stringMatching(/^Free for 14 days\. Then \$2\.99 on .+ I agree to pay \$2\.99 a month after the trial until I cancel, and to the terms and refund policy\.$/) }]);
});

test("back from Stripe it waits for the server to hear of it", async ({ freshPage: page }) => {
  await open(page);
  const email = await confirmedAccount(page);
  await go(page, "#/billing/done");
  await expect(page.getByText("Waiting for Stripe…")).toBeVisible();
  subscribe(email, "trialing", 14);
  await expect(page.getByText(/^Trial ends .+\. Then \$2\.99 a month\.$/)).toBeVisible();
  await button(page, "Continue").click();
  await expect(page.getByTestId("list-card").first()).toBeVisible();
  await expect.poll(() => page.evaluate(async () => (await window.__velvet!.call<{ status: string }>({ op: "sync" })).status)).toBe("idle");
});

test("Settings shows the subscription and opens Stripe at the right step", async ({ freshPage: page }) => {
  const sent = await open(page);
  const email = await confirmedAccount(page);
  const cases: [string, number, number, RegExp, string, unknown][] = [
    ["active", 30, 0, /^Renews .+ for \$2\.99\.$/, "Cancel subscription", "cancel"],
    ["active", 30, 1, /^Cancelled\. Sync works until .+\.$/, "Resume", null],
    ["past_due", -1, 0, /^Payment failed\. Update your card to keep syncing\.$/, "Update card", "card"],
  ];
  for (const [status, days, ends, text, action, step] of cases) {
    subscribe(email, status, days, ends);
    await openApp(page, { paired: false });
    await button(page, "Settings").click();
    await button(page, "Account and devices").click();
    const section = page.getByRole("region", { name: "Subscription" });
    await expect(section.getByText(text)).toBeVisible();
    await section.getByRole("button", { name: action }).click();
    await page.waitForURL(STRIPE);
    expect(sent.portal.pop()).toEqual({ open: step });
  }
});

test("someone who isn't signed in can manage a lapsed subscription, and nothing stays behind", async ({ freshPage: page, browser }) => {
  await open(page);
  const email = await confirmedAccount(page);
  subscribe(email, "canceled", -50);
  const before = sessions(email);
  const other = await (await browser.newContext()).newPage();
  try {
    const sent = await open(other);
    await go(other, "#/billing");
    await other.getByRole("textbox", { name: "Email" }).fill(email);
    await other.getByLabel("Password", { exact: true }).fill("not the password");
    await button(other, "Sign in").click();
    await expect(other.getByRole("alert")).toBeVisible();
    await other.getByLabel("Password", { exact: true }).fill(TEST_PASSWORD);
    await button(other, "Sign in").click();
    await liveIn(other, "United States");
    // The trial was used: it charges today.
    await expect(other.getByText("$2.99 today, and every month until you cancel.")).toBeVisible();
    expect(sessions(email)).toBe(before + 1);
    await other.getByRole("checkbox").check();
    await button(other, "Continue to payment").click();
    await other.waitForURL(STRIPE);
    expect(sent.checkout).toHaveLength(1);
    expect(sessions(email)).toBe(before);
    await openApp(other, { paired: false });
    expect(await other.evaluate(() => window.__velvet!.call({ op: "deviceMode" }))).toBe("welcome");
  } finally {
    await other.context().close();
  }
});

test("its sign-in asks for the second step's code", async ({ freshPage: page, browser }) => {
  await open(page);
  const email = await confirmedAccount(page);
  subscribe(email, "active", 20);
  const secret = await page.evaluate(async (password) => {
    const { secret } = await window.__velvet!.call<{ secret: string }>({ op: "secondStepApp", password });
    return secret;
  }, TEST_PASSWORD);
  await page.evaluate((code) => window.__velvet!.call({ op: "secondStepConfirm", code }), appCode(secret));
  const other = await (await browser.newContext()).newPage();
  try {
    await open(other);
    await go(other, "#/billing");
    await other.getByRole("textbox", { name: "Email" }).fill(email);
    await other.getByLabel("Password", { exact: true }).fill(TEST_PASSWORD);
    await button(other, "Sign in").click();
    // (The code that turned it on is used up: the next one.)
    await other.getByLabel("Code", { exact: true }).fill(appCode(secret, 1));
    await button(other, "Sign in").click();
    await expect(other.getByText(`Signed in as ${email}`)).toBeVisible();
  } finally {
    await other.context().close();
  }
});

/** `page` signs in on the billing page alone. */
async function signInThere(page: Page, email: string) {
  await go(page, "#/billing");
  await page.getByRole("textbox", { name: "Email" }).fill(email);
  await page.getByLabel("Password", { exact: true }).fill(TEST_PASSWORD);
  await button(page, "Sign in").click();
  await expect(page.getByText(`Signed in as ${email}`)).toBeVisible();
}

test("each page acts only for the account it shows, and its sign-in ends with it", async ({ freshPage: page, browser }) => {
  await open(page);
  const [a, b] = [await confirmedAccount(page), `t-${randomUUID()}@example.test`];
  // The other account, made on a browser of its own.
  const maker = await (await browser.newContext()).newPage();
  const context = await browser.newContext();
  try {
    await open(maker);
    accounts("UPDATE accounts SET email = ? WHERE email = ?", b, await confirmedAccount(maker));
    const one = await context.newPage();
    await open(one);
    await signInThere(one, a);
    expect(sessions(a)).toBe(2);
    // (As when the page is left. Playwright drops what a page that is really gone sends through a route.)
    await one.evaluate(() => window.dispatchEvent(new PageTransitionEvent("pagehide")));
    await expect.poll(() => sessions(a)).toBe(1);
    await expect(one.getByText("Sign in to continue")).toBeVisible();

    // A second page's sign-in changes nothing for the first.
    const sent = await open(one);
    await signInThere(one, a);
    await one.evaluate(
      ([email, password]) => window.__velvet!.call({ op: "billingLogin", email, password }),
      [b, TEST_PASSWORD] as const,
    );
    await liveIn(one, "United States");
    // Its trial is used up elsewhere before it orders: other terms, so it has to agree again.
    accounts("UPDATE accounts SET trial_used = 1 WHERE email = ?", a);
    await one.getByRole("checkbox").check();
    await button(one, "Continue to payment").click();
    await expect(one.getByText("This page was out of date. Check it and try again.")).toBeVisible();
    await expect(one.getByText("$2.99 today, and every month until you cancel.")).toBeVisible();
    await expect(one.getByRole("checkbox")).not.toBeChecked();
    expect(sent.checkout).toHaveLength(0);
    const tokens: (string | null)[] = [];
    await one.route("**/account/api/billing/checkout", async (r) => {
      tokens.push(await r.request().headerValue("authorization"));
      await r.fulfill({ json: { url: STRIPE } });
    });
    const mine = one.waitForRequest((r) => r.url().endsWith("/account/api/me"));
    await one.getByRole("checkbox").check();
    await button(one, "Continue to payment").click();
    const asked = await (await mine).headerValue("authorization");
    await one.waitForURL(STRIPE);
    expect(tokens).toEqual([asked]);
    await expect.poll(() => sessions(a)).toBe(1);
  } finally {
    await context.close();
    await maker.context().close();
  }
});

test("a sign-in that finishes after the page was left is ended", async ({ freshPage: page, browser }) => {
  await open(page);
  const email = await confirmedAccount(page);
  const context = await browser.newContext();
  try {
    const other = await context.newPage();
    await open(other);
    let answer = () => {};
    const held = new Promise<void>((resolve) => (answer = resolve));
    let made = false;
    await other.route("**/account/api/login", async (r) => {
      const response = await r.fetch({ url: `${server.url}/account/api/login` });
      made = true;
      await held;
      await r.fulfill({ response });
    });
    await go(other, "#/billing");
    await other.getByRole("textbox", { name: "Email" }).fill(email);
    await other.getByLabel("Password", { exact: true }).fill(TEST_PASSWORD);
    await button(other, "Sign in").click();
    await expect.poll(() => made).toBe(true);
    expect(sessions(email)).toBe(2);
    await go(other, "#/signup");
    await expect(other.getByRole("heading", { name: "Welcome to Velvet" })).toBeVisible();
    answer();
    await expect.poll(() => sessions(email)).toBe(1);
  } finally {
    await context.close();
  }
});

test("a device signed in to another account meanwhile orders nothing", async ({ freshPage: page }) => {
  const sent = await open(page);
  await confirmedAccount(page);
  await go(page, "#/billing");
  await liveIn(page, "United States");
  await page.getByRole("checkbox").check();
  await page.evaluate(() => window.__velvet!.call({ op: "signOut", removeData: true }));
  const other = await confirmedAccount(page);
  await button(page, "Continue to payment").click();
  await expect(page.getByText(`Signed in as ${other}`)).toBeVisible();
  await expect(page.getByRole("checkbox")).toHaveCount(0); // it asks where they live again
  expect(sent.checkout).toHaveLength(0);
});

/** Checking a free link's code needs Stripe: the server is asked without it. What was sent for it. */
async function withoutStripe(page: Page): Promise<unknown[]> {
  const sent: unknown[] = [];
  await page.route("**/account/api/signup", async (r) => {
    const { free, ...body } = r.request().postDataJSON() as { free?: unknown };
    sent.push(free);
    await r.fulfill({ response: await r.fetch({ url: `${server.url}/account/api/signup`, postData: body }) });
  });
  return sent;
}

for (const closed of [false, true])
  test(`a free link makes an account that syncs for free once the address is confirmed${closed ? ", before the launch too" : ""}`, async ({ freshPage: page }) => {
    await open(page, closed);
    const sent = await withoutStripe(page);
    const email = `t-${randomUUID()}@example.test`;
    await go(page, "#/free/FRIENDS-26");
    const create = button(page, "Create account");
    await page.getByRole("textbox", { name: "Email" }).fill(email);
    await page.getByLabel("Password", { exact: true }).fill(TEST_PASSWORD);
    await page.getByLabel("Repeat password").fill(TEST_PASSWORD);
    await expect(page.getByLabel("Invite code")).toHaveCount(0);
    await expect(page.getByLabel("Server")).toHaveCount(0);
    await expect(page.getByText("Free. No card needed.")).toBeVisible();
    await page.getByRole("checkbox", { name: "I agree to the" }).check();
    await expect(create).toBeDisabled();
    await liveIn(page, "Canada");
    await expect(page.getByRole("link", { name: "self-host Velvet" })).toBeVisible();
    await expect(create).toBeDisabled();
    await liveIn(page, "United States");
    await expect(create).toBeDisabled();
    await page.getByRole("checkbox", { name: "I'm 16 or older." }).check();
    await create.click();
    await page.getByRole("checkbox", { name: "I've saved them" }).check();
    expect(sent).toEqual([{ code: "FRIENDS-26", consent: "Free. No card needed. Start now. I agree to the terms and refund policy.", country: "US" }]);
    await button(page, "Continue").click();
    await expect(page.getByText("Confirm your email to start syncing.")).toBeVisible();
    await button(page, "Continue").click();
    await expect(page.getByText("Open the link we emailed you, then continue here.")).toBeVisible();
    await button(page, "Continue").click();
    await expect(page.getByText("Your email isn't confirmed yet.")).toBeVisible();
    // The emailed link was opened: the server makes the subscription.
    accounts("UPDATE accounts SET email_verified = 1 WHERE email = ?", email);
    subscribe(email, "active", 30);
    await button(page, "Continue").click();
    await expect(page.getByRole("checkbox")).toHaveCount(0);
    await expect(page.getByText("Open the link we emailed you, then continue here.")).toHaveCount(0);
  });

test("someone with an account signs in from a free link", async ({ freshPage: page }) => {
  await open(page, true);
  await go(page, "#/free/FRIENDS-26");
  await button(page, "Sign in instead").click();
  await expect(page.getByRole("heading", { name: "Sign in to continue" })).toBeVisible();
});

test("before the launch, everyone else reads that it is coming soon", async ({ freshPage: page }) => {
  const soon = page.getByText("Velvet Tasks Sync is coming soon. If you have a free link, open it to sign up.");
  await open(page, true);
  await expect(soon).toBeVisible();
  await expect(button(page, "Create account")).toHaveCount(0);
  await go(page, "#/billing");
  await expect(page.getByRole("heading", { name: "Sign in to continue" })).toBeVisible();
  await expect(soon).toBeVisible();
  await expect(button(page, "Create account")).toHaveCount(0);
  await button(page, "Cancel").click();
  await button(page, "Use on this device only").click();
  await button(page, "Settings").click();
  await button(page, "Turn on sync").click();
  await expect(soon).toBeVisible();
});

test("a free link asks for no card", async ({ freshPage: page }) => {
  const sent = await open(page);
  await confirmedAccount(page);
  await go(page, "#/free/FRIENDS-26");
  await liveIn(page, "United States");
  await expect(page.getByText("Free. No card needed.")).toBeVisible();
  await expect(page.getByRole("radio")).toHaveCount(0);
  await expect(page.getByText("$")).toHaveCount(0);
  await page.getByRole("checkbox").check();
  await button(page, "Continue").click();
  await page.waitForURL(STRIPE);
  expect(sent.checkout).toEqual([expect.objectContaining({ code: "FRIENDS-26", consent: "Free. No card needed. Start now. I agree to the terms and refund policy." })]);
});

test("deleting the account warns about the subscription first", async ({ freshPage: page }) => {
  await open(page);
  const email = await confirmedAccount(page);
  subscribe(email, "trialing", 14);
  await openApp(page, { paired: false });
  await button(page, "Settings").click();
  await button(page, "Account and devices").click();
  await button(page, "Delete account").click();
  await expect(page.getByRole("dialog", { name: "Delete account?" }).getByRole("alert")).toContainText(/trial|subscription/i);
});

/** The link in the newest email, once there are `n` of them. */
async function emailed(n: number, link: RegExp): Promise<string> {
  await expect.poll(() => sink.messages.length, { timeout: 15_000 }).toBe(n);
  const text = sink.messages.at(-1)!.replace(/=\r?\n/g, "").replace(/=3D/g, "=");
  return link.exec(text)![0];
}

test("without signing in, an emailed link leads to Stripe's page to cancel", async ({ freshPage: page, browser }) => {
  await open(page);
  const email = await confirmedAccount(page);
  subscribe(email, "active", 20);
  accounts("UPDATE accounts SET stripe_customer = 'cus_1' WHERE email = ?", email);
  const before = sink.messages.length;
  const other = await (await browser.newContext()).newPage();
  try {
    await open(other);
    const opened: unknown[] = [];
    await other.route("**/account/api/billing/cancel", (r) => {
      opened.push(r.request().postDataJSON());
      return r.fulfill({ json: { url: STRIPE } });
    });
    await go(other, "#/billing");
    await other.getByRole("link", { name: "Cancel without signing in" }).click();
    const said = other.getByText("Check your email. If you have a subscription, the link is there.");
    // Someone without an account reads the same.
    for (const address of ["nobody@example.test", email]) {
      await other.getByRole("textbox", { name: "Email" }).fill(address);
      await button(other, "Send link").click();
      await expect(said).toBeVisible();
      await button(other, "Close").click();
      await go(other, "#/cancel");
    }
    const hash = await emailed(before + 1, /#\/cancel\?token=[\w-]+/);
    await go(other, hash);
    await button(other, "Cancel subscription").click();
    await other.waitForURL(STRIPE);
    expect(opened).toEqual([{ token: hash.split("=")[1] }]);
    await openApp(other, { paired: false });
    await go(other, "#/cancel/done");
    await expect(other.getByText("If you cancelled, sync works until")).toBeVisible();
    // The real server refuses a link it didn't send.
    await other.unroute("**/account/api/billing/cancel");
    await go(other, "#/cancel?token=x");
    await button(other, "Cancel subscription").click();
    await expect(other.getByRole("alert")).toHaveText("This link is invalid or has expired.");
  } finally {
    await other.context().close();
  }
});

test("where it isn't sold, an emailed link puts the address on the waiting list, and takes it off", async ({ freshPage: page }) => {
  await open(page);
  const email = await confirmedAccount(page);
  await go(page, "#/billing");
  await liveIn(page, "Germany");
  const before = sink.messages.length;
  await page.getByRole("textbox", { name: "Email" }).fill(email);
  // Enter asks, and leaves the form around it alone.
  await page.getByRole("textbox", { name: "Email" }).press("Enter");
  await expect(page.getByText("Check your email and open the link to confirm.")).toBeVisible();
  const hash = await emailed(before + 1, /#\/waiting\?token=[\w-]+/);
  const waiting = () => accounts<{ email: string; country: string; confirmed: number }>("SELECT email, country, confirmed_ms IS NOT NULL AS confirmed FROM waiting");
  expect(waiting()).toEqual([{ email, country: "DE", confirmed: 0 }]);
  await go(page, hash);
  await expect(page.getByText("We'll email you when Velvet Tasks Sync opens in Germany. Then we'll delete your email.")).toBeVisible();
  expect(waiting()).toEqual([{ email, country: "DE", confirmed: 1 }]);
  await button(page, "Remove my email").click();
  await expect(page.getByText("Your email is removed.")).toBeVisible();
  expect(waiting()).toEqual([]);
  await button(page, "Close").click();
  await go(page, hash);
  await expect(page.getByRole("alert")).toHaveText("This link is invalid or has expired.");
});

test("asking for a refund takes a name, an address and a second look, and sends a copy", async ({ freshPage: page }) => {
  await open(page);
  const email = await confirmedAccount(page);
  subscribe(email, "active", 20);
  const before = sink.messages.length;
  await openApp(page, { paired: false });
  await go(page, "#/withdraw");
  await expect(page.getByText("You can get a full refund within 14 days of your first payment.")).toBeVisible();
  // Signed in: the address is there.
  await expect(page.getByRole("textbox", { name: "Email of your account" })).toHaveValue(email);
  await page.getByRole("textbox", { name: "Name" }).fill("Ana Maria");
  await button(page, "Continue").click();
  await expect(page.getByText("Cancel my subscription and refund my payment.")).toBeVisible();
  expect(sink.messages).toHaveLength(before);
  await button(page, "Back").click();
  await expect(page.getByRole("textbox", { name: "Name" })).toHaveValue("Ana Maria");
  await button(page, "Continue").click();
  // It counts when it is sent, so when that fails there is another way.
  await page.route("**/account/api/billing/withdraw", (r) => r.fulfill({ status: 502, json: { error: "mail_failed", message: "x" } }));
  await button(page, "Request refund").click();
  await expect(page.getByRole("alert")).toHaveText("Couldn't send it. Try again in a moment. Or email it to help@example.test.");
  await page.unroute("**/account/api/billing/withdraw");
  await button(page, "Request refund").click();
  await expect(page.getByText("Request sent. We've emailed you a copy.")).toBeVisible();
  await expect.poll(() => sink.messages.length, { timeout: 15_000 }).toBe(before + 2);
  const to = (address: string) => sink.messages.slice(before).filter((m) => new RegExp(`^To: .*${address}`, "im").test(m));
  expect(to("help@example.test")).toHaveLength(1);
  expect(to(email)[0]).toContain("Name: Ana Maria");
});

test("a forgotten password can be reset from the billing page", async ({ freshPage: page, browser }) => {
  await open(page);
  const email = await confirmedAccount(page);
  const before = sink.messages.length;
  const other = await (await browser.newContext()).newPage();
  try {
    await open(other);
    await go(other, "#/billing");
    const forgot = button(other, "Forgot password?");
    await expect(forgot).toBeDisabled();
    await other.getByRole("textbox", { name: "Email" }).fill(email);
    await forgot.click();
    await expect(other.getByText("If that address has an account, we sent it a link.")).toBeVisible();
    await emailed(before + 1, /#\/reset\?token=[\w-]+/);
  } finally {
    await other.context().close();
  }
});
