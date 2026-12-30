/**
 * Signing in through the browser of the system. The test is that browser: it reads the address that the app
 * hands to the system, and brings an answer to where the app waits. What the server does in between is tested
 * with the server (`crates/server/tests/http/sso/app/`, `web/e2e/sso-app.spec.ts`).
 */
import { createHash } from "node:crypto";

import { expect, test, type ElectronApplication, type Page } from "@playwright/test";

import {
  answerWith,
  asked,
  closeWindows,
  dataWith,
  follow,
  opened,
  pressOn,
  visible,
  windowAt,
  World,
} from "./support/app.ts";
import { begun, frameIn, goTo, sendWindow, titles, watch } from "./support/person.ts";
import { CLAIM, CODE, SIGNED_IN, type StandIn } from "./support/stand-in.ts";

let world: World;
test.beforeEach(() => {
  world = new World();
});
test.afterEach(() => world.end());

const START = "/app-sign-in?provider=oidc&purpose=sign_in&next=%2Fw%2Ffamily";
const STOP = "/app-sign-in/stop";

async function started(): Promise<{ server: StandIn; app: ElectronApplication; page: Page }> {
  const server = await world.server();
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);
  await watch(app);
  return { server, app, page };
}

/** What the app gave the browser the last time, once it has opened it this often. */
async function inBrowser(app: ElectronApplication, times = 1): Promise<URL> {
  await expect.poll(async () => (await opened(app)).length).toBe(times);
  return new URL((await opened(app)).at(-1) ?? "");
}

const parameter = (address: URL, name: string): string => address.searchParams.get(name) ?? "";

/** The browser goes to where the app waits, with this. What it shows then, or that nobody is there. */
async function brings(address: URL, told: Record<string, string>): Promise<string> {
  const search = new URLSearchParams({ state: parameter(address, "state"), ...told });
  try {
    const answer = await fetch(
      `http://127.0.0.1:${parameter(address, "port")}/?${search.toString()}`,
    );
    return `${String(answer.status)} ${await answer.text()}`;
  } catch {
    return "nobody";
  }
}

/** The page says that nobody waits, as `stopInBrowser` of the web app does. It needs no press for that. */
const stopWaiting = (page: Page): Promise<void> =>
  page.evaluate((stop) => {
    window.open(stop);
  }, STOP);

/** Waits until nobody listens there, without an answer that the app would take, and then brings one. */
async function nobodyWaits(address: URL): Promise<void> {
  await expect.poll(() => brings(address, { state: "" })).toBe("nobody");
  expect(await brings(address, { code: CODE })).toBe("nobody");
}

const claims = (server: StandIn): StandIn["asked"] =>
  server.asked.filter(({ path }) => path === CLAIM);

test("the window stays, the browser opens, and the session of the app is the new one", async () => {
  const { server, app, page } = await started();
  await follow(page, START);
  const address = await inBrowser(app);
  expect(`${address.origin}${address.pathname}`).toBe(`${server.origin}/app-sign-in`);
  expect([...address.searchParams.keys()]).toEqual([
    "provider",
    "purpose",
    "challenge",
    "state",
    "port",
  ]);
  // The page is where it was, and the server was asked for no other.
  expect(page.url()).toBe(`${server.origin}/`);
  expect(server.asked.filter(({ path }) => path.startsWith("/app-sign-in"))).toEqual([]);

  // Somebody else's answer is none, and the app goes on waiting.
  expect(await brings(address, { state: "0".repeat(64), code: CODE })).toBe("404 ");
  expect(claims(server)).toEqual([]);
  expect(await brings(address, { code: CODE })).toContain("You can close this tab.");

  await expect(page.getByRole("heading")).toHaveText("Stand-in /w/family");
  const [claim, ...more] = claims(server);
  expect(more).toEqual([]);
  const verifier = /"verifier":"(?<text>[0-9a-f]{64})"/.exec(claim?.body ?? "")?.groups?.["text"];
  expect(claim?.body).toBe(JSON.stringify({ purpose: "sign_in", code: CODE, verifier }));
  const hash = createHash("sha256")
    .update(verifier ?? "")
    .digest("hex");
  expect(hash).toBe(parameter(address, "challenge"));
  // It came as from the server's own page, with the cookies that the app has for the server.
  expect(claim?.site).toBe("same-origin");
  expect(claim?.cookie).toContain("seen=yes");
  expect(claim?.cookie).toContain("strict=yes");
  // The server put the new cookie where the pages of the window have theirs.
  const asked = server.asked.find(({ path }) => path === "/w/family");
  expect(asked?.cookie).toContain(SIGNED_IN);
  expect(asked?.site).toBe("same-origin");
  expect(await page.evaluate(() => document.cookie)).not.toContain(SIGNED_IN);
  // One answer, and nobody listens any more.
  expect(await brings(address, { code: CODE })).toBe("nobody");
  expect(claims(server)).toHaveLength(1);
});

test("a window that was closed to the tray is shown when the person comes back from the browser", async () => {
  const { app, page } = await started();
  await follow(page, START);
  const address = await inBrowser(app);
  await closeWindows(app);
  await expect.poll(() => visible(app)).toEqual([false]);
  await brings(address, { code: CODE });
  await expect.poll(() => visible(app)).toEqual([true]);
  await expect.poll(() => titles(app)).toEqual(["Stand-in /w/family"]);
});

test("after a cancel nobody waits, and an answer that comes then gets no session", async () => {
  const { server, app, page } = await started();
  await follow(page, START);
  const address = await inBrowser(app);
  await stopWaiting(page);
  await nobodyWaits(address);
  expect(app.windows()).toHaveLength(1);
  expect(claims(server)).toEqual([]);
  expect(page.url()).toBe(`${server.origin}/`);
  expect(server.asked.some(({ cookie }) => cookie?.includes(SIGNED_IN))).toBe(false);

  // And it can begin again, with other secrets.
  await follow(page, START);
  const again = await inBrowser(app, 2);
  for (const name of ["challenge", "state"]) {
    expect(parameter(again, name)).not.toBe(parameter(address, name));
  }
});

test("a page with something unsaved can say that nobody waits, and nobody is asked about it", async () => {
  const { server, app, page } = await started();
  await page.goto(`${server.origin}/unsaved`);
  await answerWith(app, "leave");
  await follow(page, START);
  const address = await inBrowser(app);
  // To begin is a navigation like any other to such a page: the browser asks it, and the app the person.
  const before = await asked(app);
  await stopWaiting(page);
  await nobodyWaits(address);
  expect(claims(server)).toEqual([]);
  expect(await asked(app)).toEqual(before);
  expect(page.url()).toBe(`${server.origin}/unsaved`);
});

test("the browser opens once more for a press, for the same sign-in", async () => {
  const { app, page } = await started();
  await follow(page, START);
  const address = await inBrowser(app);
  await follow(page, START);
  expect((await inBrowser(app, 2)).href).toBe(address.href);
  await brings(address, { code: CODE });
  await expect(page.getByRole("heading")).toHaveText("Stand-in /w/family");
});

test("the sign-in page says why nobody was signed in", async () => {
  const { server, app, page } = await started();
  await follow(page, START);
  await brings(await inBrowser(app), { error: "cancelled" });
  await expect(page).toHaveURL(`${server.origin}/login?sso=cancelled&next=%2Fw%2Ffamily`);
  expect(claims(server)).toEqual([]);

  await follow(page, START);
  await brings(await inBrowser(app, 2), { code: "ef".repeat(32) });
  await expect(page).toHaveURL(`${server.origin}/login?sso=expired&next=%2Fw%2Ffamily`);
  expect(claims(server)).toHaveLength(1);
});

test("no browser opens without a press on the page, and never for a frame", async () => {
  const { server, app, page } = await started();
  const own = await frameIn(page, "own", `${server.origin}/inner`);

  // A frame of the server's own origin, although a person has pressed something on the page.
  await pressOn(page, "h1");
  await sendWindow(own, `${server.origin}${START}`);
  await expect.poll(() => begun(app)).toHaveLength(1);
  // The page itself, for a press that was inside the frame, and once more for none at all.
  await pressOn(page, "#own");
  for (const times of [2, 3]) {
    await goTo(page, START);
    await expect.poll(() => begun(app)).toHaveLength(times);
  }

  expect(await opened(app)).toEqual([]);
  expect(page.url()).toBe(`${server.origin}/`);
});

test("a window that shows another page, or is gone, waits for nobody", async () => {
  const { server, app, page } = await started();
  await follow(page, START);
  const first = await inBrowser(app);
  await goTo(page, `${server.origin}/w/elsewhere`);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /w/elsewhere");
  await nobodyWaits(first);

  await follow(page, START);
  const second = await inBrowser(app, 2);
  await app.evaluate(({ BrowserWindow }) => {
    for (const window of BrowserWindow.getAllWindows()) window.destroy();
  });
  await nobodyWaits(second);
  expect(claims(server)).toEqual([]);
});
