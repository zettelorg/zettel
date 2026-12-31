/**
 * The app against a real server: quick capture as the server has it, in the small window that the app opens
 * for it. The stand-in of the other tests only says what such a page would do: this is the page itself.
 *
 * `mise run test:desktop:server` starts the server, claims it as Ana and says where it is.
 */
import { expect, test, type Page } from "@playwright/test";

import { addresses, dataWith, run, windowAt, World } from "../support/app.ts";

function given(name: string): string {
  const value = process.env[name] ?? "";
  if (value === "") throw new Error(`${name} is not set: mise run test:desktop:server sets it`);
  return value;
}

const origin = given("ZETTEL_DESKTOP_SERVER");
const ana = { email: given("SEEDED_EMAIL"), password: given("SEEDED_PASSWORD") };

let world: World;
test.beforeEach(() => {
  world = new World();
});
test.afterEach(() => world.end());

function part(of: unknown, name: string): unknown {
  if (typeof of !== "object" || of === null) return undefined;
  const found: unknown = Reflect.get(of, name);
  return found;
}

const listOf = (value: unknown): unknown[] => (Array.isArray(value) ? value : []);

/** What the server answers the person of this window, who is signed in. */
async function ask(page: Page, path: string): Promise<unknown> {
  const said = await page.evaluate(async (asked) => {
    const answer = await fetch(asked);
    return { status: answer.status, text: await answer.text() };
  }, path);
  expect(said.status, `GET ${path}: ${said.text}`).toBe(200);
  const body: unknown = JSON.parse(said.text);
  return body;
}

/** The text of the page with this title, as the server has it, or `null` if there is no such page. */
async function noteOf(page: Page, title: string): Promise<string | null> {
  const [workspace] = listOf(part(part(await ask(page, "/api/session"), "me"), "workspaces"));
  const id = String(part(workspace, "id"));
  const tree = await ask(page, `/api/workspaces/${id}/tree`);
  const node = listOf(part(tree, "items")).find((one) => part(one, "title") === title);
  if (node === undefined) return null;
  const body = await ask(page, `/api/workspaces/${id}/pages/${String(part(node, "id"))}/body`);
  return JSON.stringify(part(body, "blocks"));
}

test("a note that is written in the window of quick capture is a page of the server, and the window goes", async () => {
  const data = await dataWith([origin]);
  const app = await world.start(data);

  // Nobody is signed in: the server shows its own sign-in, in the window of the app.
  const main = await windowAt(app, `${origin}/`);
  await main.getByLabel("Email address").fill(ana.email);
  await main.getByLabel("Password", { exact: true }).fill(ana.password);
  await main.getByRole("button", { name: "Sign in" }).click();
  await expect(main).toHaveURL(/\/w\/family$/);
  expect(await noteOf(main, "From the desktop")).toBeNull();

  expect((await run(data, ["--capture"])).code).toBe(0);
  const capture = await windowAt(app, `${origin}/capture`);
  // The small window has the session of the large one: nobody signs in twice.
  await expect(capture.getByRole("heading", { level: 1, name: "Quick capture" })).toBeVisible();
  const note = capture.getByRole("textbox", { name: "Note", exact: true });
  await expect(note).toBeFocused();
  await capture.getByRole("textbox", { name: "Title", exact: true }).fill("From the desktop");
  await note.fill("written in the small window");
  await note.press("Control+Enter");

  // The page says that it is done once the server has the note, and the app closes the window for real.
  await expect.poll(() => addresses(app).filter((at) => at.includes("/capture"))).toEqual([]);
  expect(app.windows()).toHaveLength(1);
  expect(await noteOf(main, "From the desktop")).toContain("written in the small window");

  // The next note gets a new window, which is empty.
  expect((await run(data, ["--capture"])).code).toBe(0);
  const next = await windowAt(app, `${origin}/capture`);
  await expect(next.getByRole("textbox", { name: "Note", exact: true })).toHaveValue("");
  await expect(next.getByRole("textbox", { name: "Title", exact: true })).toHaveValue("");

  // Escape leaves without a note, and that window goes as well. The key takes the page with it, so
  // nothing answers that it was pressed.
  const gone = next.waitForEvent("close");
  await next
    .getByRole("textbox", { name: "Note", exact: true })
    .press("Escape")
    .catch(() => undefined);
  await gone;
  await expect.poll(() => addresses(app)).toEqual([main.url()]);
});
