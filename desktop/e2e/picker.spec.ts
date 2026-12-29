import { expect, test, type ElectronApplication } from "@playwright/test";

import {
  choose,
  closeWindows,
  dataWith,
  follow,
  loading,
  NAME,
  NAMED,
  opened,
  picker,
  remembered,
  run,
  showing,
  told,
  visible,
  windowAt,
  World,
} from "./support/app.ts";
import { pressAway } from "./support/person.ts";
import { VERSION, WORDS } from "./support/stand-in.ts";
import { untrusted } from "./support/untrusted.ts";

let world: World;
test.beforeEach(() => {
  world = new World();
});
test.afterEach(() => world.end());

const ADDRESS = "Address of the server";

test("the first start asks for a server, checks it and remembers it", async () => {
  const server = await world.server();
  const data = await dataWith([]);
  const app = await world.start(data);
  const screen = await picker(app);
  await expect(screen.getByRole("heading", { name: "Choose your server" })).toBeVisible();

  await screen.getByLabel(ADDRESS).fill(server.origin);
  await screen.getByRole("button", { name: "Check" }).click();
  await expect(screen.getByText(`Zettel ${VERSION} answers at ${server.origin}.`)).toBeVisible();
  // This machine itself is no network that somebody listens on.
  await expect(screen.locator("#plain")).toBeHidden();
  // The question went to that one address, and took no cookie along.
  const asked = server.asked.map(({ method, path, cookie, body }) => ({
    method,
    path,
    cookie,
    body,
  }));
  expect(asked).toEqual([{ method: "GET", path: "/api/info", cookie: null, body: "" }]);
  expect(await remembered(data)).toEqual([]);

  await pressAway(app, screen.getByRole("button", { name: "Use this server" }));
  const page = await windowAt(app, server.origin);
  await expect(page.getByRole("heading")).toHaveText("Stand-in /");
  expect(await remembered(data)).toEqual([server.origin]);
  await expect.poll(() => app.windows().length).toBe(1);
});

test("a server writes no part of what the screen says of it", async () => {
  const server = await world.server("wordy");
  const app = await world.start(await dataWith([]));
  const screen = await picker(app);
  await screen.getByLabel(ADDRESS).fill(server.origin);
  await screen.getByRole("button", { name: "Check" }).click();
  // It is a Zettel, and what it gave for a version is none.
  await expect(screen.locator("#answer")).toHaveText(
    `Zettel answers at ${server.origin}, in a version that it does not say.`,
  );
  expect(WORDS).toContain("A mirror answers at");
  await expect(screen.locator("body")).not.toContainText("mirror");
});

test("a server of plain http is taken with a warning that says what it means", async () => {
  const server = await world.server();
  const app = await world.start(await dataWith([]), [NAMED]);
  const screen = await picker(app);
  await screen.getByLabel(ADDRESS).fill(server.named(NAME));
  await screen.getByRole("button", { name: "Check" }).click();
  await expect(screen.locator("#plain")).toBeVisible();
  await expect(screen.locator("#plain")).toContainText(
    "anybody on the way can read it and change it",
  );
  await pressAway(app, screen.getByRole("button", { name: "Use this server" }));
  await windowAt(app, server.named(NAME));
});

test("an address that is no Zettel is not taken, and each kind says why", async () => {
  const [other, elsewhere] = [await world.server("other"), await world.server("elsewhere")];
  const closed = await world.server();
  const secret = await world.server("zettel", untrusted());
  const data = await dataWith([]);
  const app = await world.start(data);
  const screen = await picker(app);
  // The address at which nobody answers is the one of a server that ends only now. Whatever listens in
  // this test has its port by now: the other servers, and the two doors that the tool of the test has the
  // app open for itself. One that ended before them could leave its port to one of them.
  await closed.close();

  const refusals = [
    ["", "Type the address of your server."],
    ["ftp://example.org", "Only an address that begins with https:// or http:// can be a server."],
    ["file:///etc/passwd", "Only an address that begins with https:// or http:// can be a server."],
    ["https://ana:secret@example.org", "Leave the name and the password out of the address."],
    [other.origin, "Something answered there, but it is not a Zettel server."],
    [elsewhere.origin, "That address sends on to another place."],
    [closed.origin, "Nothing answered at that address."],
    [secret.origin, "The certificate of that address is not one that this computer trusts"],
    // A server of plain http, typed without `http://`: it is asked with https, which it does not speak.
    [new URL(other.origin).host, "That address does not answer with https."],
  ] as const;
  for (const [address, why] of refusals) {
    await screen.getByLabel(ADDRESS).fill(address);
    await screen.getByRole("button", { name: "Check" }).click();
    await expect(screen.locator("#refused"), address).toContainText(why);
    await expect(screen.getByRole("button", { name: "Use this server" })).toBeHidden();
  }
  // The one with the certificate was asked nothing, and the one that sends on was not followed.
  expect(secret.asked).toEqual([]);
  expect(elsewhere.asked.map(({ path }) => path)).toEqual(["/api/info"]);
  expect(await remembered(data)).toEqual([]);
});

test("the screen that chooses a server goes nowhere itself", async () => {
  const server = await world.server();
  const app = await world.start(await dataWith([]));
  const screen = await picker(app);
  // The screen writes the version into its title once it knows it.
  await expect(screen).toHaveTitle(/^Zettel \d/);
  const before = await showing(app);
  await follow(screen, `${server.origin}/`);
  await follow(screen, `${server.origin}/`, "_blank");
  await screen.evaluate((address) => {
    window.open(address);
  }, `${server.origin}/`);
  // It is still the screen, and it still gets its answers.
  expect(await screen.evaluate(() => document.querySelector("h1")?.textContent)).toBe(
    "Choose your server",
  );
  await expect.poll(() => showing(app)).toEqual(before);
  expect(server.asked).toEqual([]);
});

test("the remembered servers are listed, opened and forgotten", async () => {
  const [first, second] = [await world.server(), await world.server()];
  const data = await dataWith([first.origin, second.origin]);
  const app = await world.start(data);
  // The last one that was chosen is the one that opens.
  await windowAt(app, second.origin);

  await choose(app, "Choose a server…");
  const screen = await picker(app);
  await expect(screen.getByRole("listitem")).toHaveText([
    new RegExp(`^${first.origin}Open`),
    new RegExp(`^${second.origin}chosenOpen`),
  ]);
  await pressAway(app, screen.getByRole("listitem").first().getByRole("button", { name: "Open" }));
  await windowAt(app, first.origin);

  await choose(app, "Choose a server…");
  const again = await picker(app);
  const forget = again.getByRole("listitem").first().getByRole("button", { name: "Forget" });
  await forget.click();
  // Not at the first press.
  expect(await remembered(data)).toEqual([first.origin, second.origin]);
  await again.getByRole("button", { name: "Forget and sign out here?" }).click();
  await expect(again.getByRole("listitem")).toHaveCount(1);
  expect(await remembered(data)).toEqual([second.origin]);
});

test("a server whose certificate is not trusted is not shown", async () => {
  const secret = await world.server("zettel", untrusted());
  const app = await world.start(await dataWith([secret.origin]));
  const screen = await picker(app);
  await expect(screen.getByRole("alert")).toContainText(
    `The certificate of ${secret.origin} is not one that this computer trusts`,
  );
  expect(secret.asked).toEqual([]);
  await expect.poll(() => app.windows().length).toBe(1);
});

test("a server that sends its first page to another place is not shown, and no browser is opened", async () => {
  // It was a Zettel when it was chosen, and answers with another address now.
  const moved = await world.server("elsewhere");
  const app = await world.start(await dataWith([moved.origin]));
  const screen = await picker(app);
  await expect(screen.getByRole("alert")).toContainText(
    `${moved.origin} sends the app on to another place before it shows anything.`,
  );
  // No empty window is left, and nobody pressed a link: the system's browser is not asked.
  await expect.poll(() => app.windows().length).toBe(1);
  expect(await opened(app)).toEqual([]);
});

test("the screen says which version this is, and where the newest one is", async () => {
  const app = await world.start(await dataWith([]));
  const screen = await picker(app);
  const version = await app.evaluate(({ app: electron }) => electron.getVersion());
  await expect(screen.locator("#version")).toHaveText(`Version ${version}`);
  await expect(screen.getByText("The app does not update itself")).toBeVisible();
  await screen.getByRole("button", { name: "Look for a newer version" }).click();
  await expect
    .poll(() => opened(app))
    .toEqual(["https://github.com/zettelorg/zettel/releases/latest"]);
});

test("“Choose a server…” brings back the screen that is there, with what was typed in it", async () => {
  const app = await world.start(await dataWith([]));
  const screen = await picker(app);
  await screen.getByLabel(ADDRESS).fill("notes.example");
  await closeWindows(app);
  await expect.poll(() => visible(app)).toEqual([false]);

  await choose(app, "Choose a server…");
  await expect.poll(() => visible(app)).toEqual([true]);
  await expect(screen.getByLabel(ADDRESS)).toHaveValue("notes.example");
  expect(app.windows()).toHaveLength(1);
});

test("the screen that chooses a server is loaded once more when it did not load", async () => {
  const app = await world.start(await dataWith([]));
  const screen = await picker(app);
  // The first load has ended for the app too, so that the next one is not taken for its end.
  await expect.poll(() => loading(app)).toEqual([false]);
  // An address at which nobody answers, in the place of the screen: a load that fails.
  const failed = await app.evaluate(({ BrowserWindow }) => {
    const [window] = BrowserWindow.getAllWindows();
    if (window === undefined) return "no window";
    return new Promise<string>((resolve) => {
      window.webContents.once("did-fail-load", (_event, _code, said) => {
        resolve(said);
      });
      window.webContents.loadURL("http://127.0.0.1:1/").catch(() => undefined);
    });
  });
  expect(failed).toBe("ERR_UNSAFE_PORT");
  await picker(app);
  await expect(screen.getByRole("heading", { level: 1 })).toHaveText("Choose your server");
});

/** The ways in which somebody asks for the screen again. */
const ASKS: Record<string, (app: ElectronApplication, data: string) => Promise<void>> = {
  "“Choose a server…”": (app) => choose(app, "Choose a server…"),
  "a second start": async (_app, data) => {
    expect((await run(data, [])).code).toBe(0);
  },
};

for (const [how, ask] of Object.entries(ASKS)) {
  test(`a screen that did not load after all says so, and ${how} loads it`, async () => {
    const data = await dataWith([]);
    const app = await world.start(data);
    const screen = await picker(app);
    await expect.poll(() => loading(app)).toEqual([false]);
    // Every request for a page of the app's own is refused: the load fails, and so does each one that
    // the app tries by itself after it.
    await app.evaluate(({ BrowserWindow, session }) => {
      session.fromPartition("picker").webRequest.onBeforeRequest((_details, answer) => {
        answer({ cancel: true });
      });
      for (const window of BrowserWindow.getAllWindows()) window.webContents.reload();
    });
    // The person is told once, with the way on, and the app has stopped loading.
    await expect
      .poll(() => told(app))
      .toEqual([
        "Zettel could not show the screen that chooses a server. “Choose a server…” in the menu of Zettel, or of its icon in the tray, tries again. (ERR_BLOCKED_BY_CLIENT)",
      ]);
    await expect.poll(() => loading(app)).toEqual([false]);
    expect(screen.url()).toMatch(/^chrome-error:/);

    // Nothing stands in the way any more, and the window is still the one that shows nothing.
    await app.evaluate(({ session }) => {
      session.fromPartition("picker").webRequest.onBeforeRequest(null);
    });
    await ask(app, data);
    await picker(app);
    await expect(screen.getByRole("heading", { level: 1 })).toHaveText("Choose your server");
    expect(app.windows()).toHaveLength(1);
    expect(await told(app)).toHaveLength(1);
  });
}
