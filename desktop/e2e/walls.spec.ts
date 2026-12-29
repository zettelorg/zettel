/**
 * Rules about who may do what that a page cannot be made to show by itself in a test: a file that is
 * offered, a certificate of the person, a `<webview>`, a notification of a server whose window is gone.
 * Where the system would have to take part, as with a certificate, the app is asked as the browser asks it.
 */
import { expect, test } from "@playwright/test";

import {
  choose,
  closeWindows,
  dataWith,
  follow,
  NAME,
  NAMED,
  picker,
  press,
  shown,
  visible,
  windowAt,
  World,
} from "./support/app.ts";
import { begun, offered, pressAway, watch } from "./support/person.ts";
import { FILE } from "./support/stand-in.ts";

let world: World;
test.beforeEach(() => {
  world = new World();
});
test.afterEach(() => world.end());

test("only what the server itself offers is saved", async () => {
  const [server, other] = [await world.server(), await world.server()];
  const app = await world.start(await dataWith([server.origin]), [NAMED]);
  const page = await windowAt(app, server.origin);
  await watch(app);

  await follow(page, `${server.origin}${FILE}`);
  await expect.poll(() => offered(app)).toEqual([`taken ${server.origin}${FILE}`]);

  // A frame of another site offers a file of its own, which a browser would save without a word.
  await page.evaluate(
    (address) => {
      const frame = document.createElement("iframe");
      frame.src = address;
      document.body.append(frame);
    },
    `${other.named(NAME)}${FILE}`,
  );
  await expect
    .poll(() => offered(app))
    .toEqual([`taken ${server.origin}${FILE}`, `refused ${other.named(NAME)}${FILE}`]);
});

test("a certificate of the person is for the chosen server alone", async () => {
  const [server, provider] = [await world.server(), await world.server()];
  const app = await world.start(await dataWith([server.origin]));
  await windowAt(app, server.origin);
  /** Somebody asks for a certificate in the window, as the browser tells the app of it. */
  const asks = (address: string): Promise<string> =>
    app.evaluate(({ app: electron, BrowserWindow }, asking) => {
      const said = { app: "leaves it to the browser", given: "nothing yet" };
      const event = {
        preventDefault: () => {
          said.app = "answers itself";
        },
      };
      const give = (certificate?: unknown): void => {
        said.given = certificate === undefined ? "none" : "one";
      };
      const [window] = BrowserWindow.getAllWindows();
      electron.emit("select-client-certificate", event, window?.webContents, asking, [{}], give);
      return `${said.app}: ${said.given}`;
    }, address);

  expect(await asks(`${server.origin}/`)).toBe("leaves it to the browser: nothing yet");
  // A provider of sign-ins, a frame in a page, anybody else: no certificate, and no question.
  expect(await asks(`${provider.origin}/`)).toBe("answers itself: none");
  expect(await asks("https://example.org/")).toBe("answers itself: none");
  expect(await asks(server.named(NAME))).toBe("answers itself: none");
});

test("no page gets a webview", async () => {
  const server = await world.server();
  const app = await world.start(await dataWith([server.origin]));
  const page = await windowAt(app, server.origin);
  // The tag is nothing that the page's browser knows.
  expect(
    await page.evaluate(() => typeof Reflect.get(document.createElement("webview"), "loadURL")),
  ).toBe("undefined");
  // And if it were, the app would be asked before one is attached, and says no.
  const answer = await app.evaluate(({ BrowserWindow }) => {
    const said = { app: "attaches it" };
    const event = {
      preventDefault: () => {
        said.app = "refuses it";
      },
    };
    const [window] = BrowserWindow.getAllWindows();
    window?.webContents.emit("will-attach-webview", event, {}, { src: "https://example.org/" });
    return said.app;
  });
  expect(answer).toBe("refuses it");
});

test("a notification opens its path in the window of its own server, and in no other", async () => {
  const [first, second] = [await world.server(), await world.server()];
  // The last one is the chosen one, whose window opens.
  const app = await world.start(await dataWith([first.origin, second.origin]));
  const page = await windowAt(app, second.origin);
  const notice = { title: "Ana wrote to you", body: "On the page Garden", tag: "mention-1" };
  await page.evaluate(
    (told) => window.zettelDesktop?.notify({ ...told, path: "/w/of-the-second" }),
    notice,
  );
  await expect.poll(() => shown(app)).toHaveLength(1);

  // The window shows the other server now. A desktop may still show what the first one asked for.
  await choose(app, "Choose a server…");
  const screen = await picker(app);
  await pressAway(app, screen.getByRole("listitem").first().getByRole("button", { name: "Open" }));
  const other = await windowAt(app, first.origin);
  await watch(app);
  await other.evaluate(
    (told) => window.zettelDesktop?.notify({ ...told, path: "/w/of-the-first" }),
    notice,
  );
  await expect.poll(() => shown(app)).toHaveLength(2);
  await closeWindows(app);
  await expect.poll(() => visible(app)).toEqual([false]);

  // Pressing the old one neither brings up a window that is not its own, nor sends it anywhere.
  await press(app, 0);
  expect(await visible(app)).toEqual([false]);
  // The window's own does both, and after the old one: so the old one has had its turn.
  await press(app, 1);
  await expect.poll(() => visible(app)).toEqual([true]);
  await expect(other.getByRole("heading")).toHaveText("Stand-in /w/of-the-first");
  expect(await begun(app)).toEqual([`${first.origin}/w/of-the-first`]);
  expect(first.asked.map(({ path }) => path)).not.toContain("/w/of-the-second");
});
