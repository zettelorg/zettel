import { readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import {
  type Browser,
  type BrowserContext,
  expect,
  request,
  test,
  type Page,
} from "@playwright/test";

import type { MovePage, NewPage } from "../../src/api/types.ts";
import {
  call,
  claim,
  expectFits,
  newPerson,
  ORIGIN,
  pathOf,
  type Plain,
  read,
  setupLink,
  whoAmI,
  workspaceId,
} from "./app.ts";
import { expectAccessible, expectAccessibleAtEverySize, sizes } from "./axe.ts";
import { answerIn, resolveThread, startThread, startThreadOn } from "./comments.ts";
import { dayFromNow, makeDatabase } from "./databases.ts";
import { join as joinFamily, makePage, ownSpace, pageAddress, teamSpace, within } from "./pages.ts";
import { ana, type Made, type Screen, screens } from "./screens.ts";

const bob = { name: "Bob", email: "bob@example.org", password: "tr0ub4dor and three more" };
const gus = { name: "Gus", email: "gus@example.org", password: "only here for the menu" };
const dan = { name: "Dan", email: "dan@example.org", password: "gone before the evening" };
const eve = { name: "Eve", email: "eve@example.org", password: "disabled for a while" };

const W = "/api/workspaces/{workspace_id}";

/**
 * Looking at all screens takes minutes, so four spec files share them, and CI looks at four at once. Every
 * screen is in one of the parts: `tooling/screens.test.ts` fails if a part has no file.
 */
export const parts = ["outside", "pages", "settings", "tokens"] as const;
type Part = (typeof parts)[number];

function partOf({ route }: Screen): Part {
  if (!route.startsWith("/w/")) return "outside";
  if (!route.startsWith("/w/$slug/settings/")) return "pages";
  return route === "/w/$slug/settings/tokens" ? "tokens" : "settings";
}

type Who = NonNullable<Screen["who"]> | "ana";
type Session = Awaited<ReturnType<BrowserContext["storageState"]>>;

/** Who is signed in where, and what there is to look at. */
interface World {
  sessions: Record<Who, Session>;
  made: Made;
}

/**
 * Where the first test leaves the world for the others. A variable would be empty after a failure,
 * because Playwright goes on in a new process.
 */
const world = join(tmpdir(), "a11y-world.json");

/** What a browser is signed in with. What else it remembers belongs to its own visit. */
async function sessionOf(page: Page): Promise<Session> {
  return { ...(await page.context().storageState()), origins: [] };
}

/** One of everything that has a screen, so that none of them is looked at while it is empty. */
async function fill(page: Page, path: { workspace_id: string }): Promise<Omit<Made, "reset">> {
  const general = { in: "space", space_id: await teamSpace(page, "General") } as const;
  const plan = await makePage(page, "Plan", general);
  const budget = await makePage(page, "Budget", { in: "page", page_id: plan });
  const notes = await makePage(page, "Notes", general);
  const old = await makePage(page, "Old plan", general);
  // What was put in the trash before the page it is in can only go somewhere else.
  const costs = await makePage(page, "Old costs", { in: "page", page_id: old });
  // What was said about a page is still to be read when the page is in the trash.
  await startThread(page, { ...path, page_id: old }, "Which plan was this?");
  for (const page_id of [costs, old]) {
    const trashed = await call(page, `POST ${W}/pages/{page_id}/trash`, {
      path: { ...path, page_id },
    });
    expect(trashed.status).toBe(200);
  }
  const mine = await makePage(page, "Presents", general);
  const restricted = await call(page, `POST ${W}/pages/{page_id}/access/restrict`, {
    path: { ...path, page_id: mine },
    body: { keep: "only_me" },
  });
  expect(restricted.status).toBe(200);
  const invite = await call(page, `POST ${W}/invites`, {
    path,
    body: { role: "member", label: "Dora", lifetime: "week" },
  });
  const group = await call(page, `POST ${W}/groups`, { path, body: { name: "Staff" } });
  const { id: user_id } = await whoAmI(page);
  const member = { ...path, group_id: read(group.body, "id"), user_id };
  const added = await call(page, `PUT ${W}/groups/{group_id}/members/{user_id}`, { path: member });
  expect(added.status).toBe(200);
  const token = await call(page, `POST ${W}/tokens`, {
    path,
    body: {
      name: "Backup",
      scope: "read",
      reach: { kind: "workspace" },
      lifetime: "week",
    },
  });
  expect(token.status).toBe(201);
  // One tag on the page that everybody looks at, and one to choose.
  const tag = await call(page, `POST ${W}/tags`, { path, body: { name: "Urgent" } });
  const later = await call(page, `POST ${W}/tags`, { path, body: { name: "Later" } });
  expect(later.status).toBe(201);
  const tag_id = read(tag.body, "id");
  const tagged = await call(page, `PUT ${W}/pages/{page_id}/tags/{tag_id}`, {
    path: { ...path, page_id: plan, tag_id },
  });
  expect(tagged.status).toBe(200);
  // On the page that everybody looks at: a thread with an answer, and one that is resolved.
  const onPlan = { ...path, page_id: plan };
  await answerIn(page, onPlan, await startThread(page, onPlan, "Is that the 14th?"), "Yes.");
  await resolveThread(page, onPlan, await startThread(page, onPlan, "The date is in."));
  // And on words of a page of its own.
  const dates = await makePage(page, "Dates", general);
  const onDates = { ...path, page_id: dates };
  const text = await call(page, `PUT ${W}/pages/{page_id}/markdown`, {
    path: onDates,
    body: { mode: "replace", markdown: "We leave on Tuesday, if it does not rain." },
  });
  expect(text.status, JSON.stringify(text.body)).toBe(200);
  const thread = await startThreadOn(page, onDates, "Tuesday", "Which one?");
  await importInto(page, path, general, plan);
  const database = await makeTasks(page, general.space_id);
  const withRows = await makePage(page, "What the garden needs", general);
  const rows = `[Garden](zettel:page/${database} "database")`;
  const shown = await call(page, `PUT ${W}/pages/{page_id}/markdown`, {
    path: { ...path, page_id: withRows },
    body: { mode: "replace", markdown: `What is to do:\n\n${rows}` },
  });
  expect(shown.status, JSON.stringify(shown.body)).toBe(200);
  // Last, because no program may put a page where a public link shows it.
  const shared = await publish(page, path, { plan, budget, hidden: mine });
  return {
    thread: `${pageAddress(dates)}#thread=${thread}`,
    tag: `/w/family/tags/${tag_id}`,
    invite: pathOf(read(invite.body, "link", "url")),
    page: pageAddress(plan),
    database: pageAddress(database),
    withRows: pageAddress(withRows),
    trashed: pageAddress(old),
    restricted: pageAddress(mine),
    loose: pageAddress(notes),
    shared,
    sharedBelow: `${shared}/${budget}`,
    notShared: `${shared}/${mine}`,
  };
}

/** A database that shows something in each of its layouts. */
const makeTasks = (page: Page, space_id: string): Promise<string> =>
  makeDatabase(
    page,
    {
      title: "Garden",
      space_id,
      columns: [
        { name: "Status", kind: "select", options: ["To do", "Doing", "Done"] },
        { name: "Due", kind: "date" },
        { name: "Who", kind: "person" },
        { name: "Cost", kind: "number" },
        { name: "Paid", kind: "checkbox" },
      ],
    },
    [
      {
        title: "Order seeds",
        values: { Status: "To do", Due: dayFromNow(0), Who: ["me"], Cost: 24.5 },
      },
      { title: "Dig the beds", values: { Status: "Doing", Due: dayFromNow(1), Paid: true } },
      { title: "Compost", values: { Status: "Done" } },
    ],
    [
      { name: "Board", layout: "board", group_by: "Status" },
      { name: "Calendar", layout: "calendar", date_property: "Due" },
    ],
  );

/**
 * Gives `plan` a public link and answers with its address. The page below it gets something of
 * every kind to read, with a link to a page that is shared and to one that is not.
 */
async function publish(
  page: Page,
  path: { workspace_id: string },
  { plan, budget, hidden }: { plan: string; budget: string; hidden: string },
): Promise<string> {
  const markdown = [
    "# What it costs",
    "A plan needs **money**, and somebody who _counts_ it. See [the rules](https://example.org/rules).",
    "- [x] ask for offers\n- [ ] compare them",
    "> Nothing is paid before the summer.",
    "| What | How much |\n| --- | --- |\n| Trains | 240 |\n| Beds | 310 |",
    "```\nsum = 550\n```",
    "```mermaid\nflowchart LR\nA[Offers] --> B[Paid]\n```",
    "```html preview\n<p>Paid in <b>May</b></p>\n```",
    `[Plan](zettel:page/${plan})`,
    `[Presents](zettel:page/${hidden})`,
  ].join("\n\n");
  const written = await call(page, `PUT ${W}/pages/{page_id}/markdown`, {
    path: { ...path, page_id: budget },
    body: { mode: "replace", markdown },
  });
  expect(written.status, JSON.stringify(written.body)).toBe(200);
  const link = await call(page, `POST ${W}/pages/{page_id}/public-links`, {
    path: { ...path, page_id: plan },
    body: { name: "Press", shows: "page_and_below", ends_at: null },
  });
  expect(link.status, JSON.stringify(link.body)).toBe(201);
  return pathOf(read(link.body, "address"));
}

/**
 * What a program did with a token of Ana's, for the list of that: it made a page in General and
 * moved it below another one.
 */
async function importInto(
  page: Page,
  path: { workspace_id: string },
  space: { in: "space"; space_id: string },
  below: string,
): Promise<void> {
  const token = await call(page, `POST ${W}/tokens`, {
    path,
    body: {
      name: "Importer",
      scope: "write",
      reach: { kind: "space", space_id: space.space_id },
      lifetime: "week",
    },
  });
  expect(token.status).toBe(201);
  const program = await request.newContext({
    baseURL: ORIGIN,
    extraHTTPHeaders: { authorization: `Bearer ${read(token.body, "secret")}` },
  });
  const pages = `/api/workspaces/${path.workspace_id}/pages`;
  const made = await program.post(pages, {
    data: { ...within(space), title: "Imported" } satisfies Plain<NewPage>,
  });
  expect(made.status(), await made.text()).toBe(201);
  const body: unknown = await made.json();
  const moved = await program.post(`${pages}/${read(body, "id")}/move`, {
    data: { parent_page_id: below, access_change: "ask" } satisfies Plain<MovePage>,
  });
  expect(moved.status(), await moved.text()).toBe(200);
  await program.dispose();
}

/** The first test of each part: a server with everything on it that the others show. */
async function makeWorld({ page, browser }: { page: Page; browser: Browser }): Promise<void> {
  await page.goto(setupLink());
  await expect(page.getByRole("heading", { level: 1, name: "Set up Zettel" })).toBeVisible();
  await expectAccessibleAtEverySize(page);
  await claim(page, ana, "Family");
  const path = { workspace_id: await workspaceId(page, "family") };
  const made = await fill(page, path);

  // A member, a guest with one page, and somebody who left a page behind.
  const bobs = await joinFamily(page, browser, bob, "member");
  // What Ana finds in her inbox.
  await startThread(bobs, { ...path, page_id: idIn(made.loose) }, "Which notes are these?");
  const guests = await joinFamily(page, browser, gus, "guest");
  const shared = await call(page, `PUT ${W}/pages/{page_id}/access`, {
    path: { ...path, page_id: idIn(made.page) },
    body: {
      user_id: (await whoAmI(guests)).id,
      level: "comment",
    },
  });
  expect(shared.status).toBe(200);
  const read_only = await call(page, `PUT ${W}/pages/{page_id}/access`, {
    path: { ...path, page_id: idIn(made.database) },
    body: { user_id: (await whoAmI(guests)).id, level: "view" },
  });
  expect(read_only.status).toBe(200);
  const dans = await joinFamily(page, browser, dan, "member");
  await makePage(dans, "Diary", { in: "space", space_id: await ownSpace(dans) });
  const { id: user_id } = await whoAmI(dans);
  const left = await call(dans, `DELETE ${W}/members/{user_id}`, { path: { ...path, user_id } });
  expect(left.status).toBe(204);
  // Somebody whose account the screens disable and enable.
  const eves = await joinFamily(page, browser, eve, "member");
  const reset = await call(page, "POST /api/admin/users/{user_id}/reset-link", {
    path: { user_id: (await whoAmI(bobs)).id },
  });

  const sessions: World["sessions"] = {
    ana: await sessionOf(page),
    guest: await sessionOf(guests),
    "without a workspace": await sessionOf(dans),
    nobody: { cookies: [], origins: [] },
  };
  // A failure of another test shows the browsers that are still open, and these are not its own.
  for (const other of [bobs, guests, dans, eves]) await other.context().close();
  const all: World = { sessions, made: { ...made, reset: pathOf(read(reset.body, "url")) } };
  writeFileSync(world, JSON.stringify(all));
}

const isWorld = (value: unknown): value is World =>
  typeof value === "object" && value !== null && "sessions" in value && "made" in value;

function readWorld(): World {
  const written: unknown = JSON.parse(readFileSync(world, "utf8"));
  if (!isWorld(written)) throw new Error("the first test left no world");
  return written;
}

/** The id in the address of a page. */
const idIn = (address: string) =>
  (address.split("/").at(-1) ?? "").replace(/^(.{8})(.{4})(.{4})(.{4})(.{12})$/, "$1-$2-$3-$4-$5");

async function look(browser: Browser, screen: Screen): Promise<void> {
  const { route, who = "ana", address, open, part } = screen;
  const { sessions, made } = readWorld();
  for (const size of sizes) {
    const page = await newPerson(browser, { storageState: sessions[who], viewport: size });
    await page.goto(address?.(made) ?? route.replace("$slug", "family"));
    await expect(page.getByRole("heading", { level: 1 }).first()).toBeVisible();
    if (open !== undefined) await expect(await open(page)).toBeVisible();
    // Nothing is still on its way: a screen that waits shows less than there is.
    await expect(page.getByRole("status", { name: /^Loading/ })).toHaveCount(0);
    await expectFits(page);
    await expectAccessible(page, part);
    await page.context().close();
  }
}

/** The tests of a spec file: whether everybody can use the screens of this part. */
export function lookAtScreens(wanted: Part): void {
  test("the setup screen, and everything that the others show", async ({ page, browser }) => {
    test.setTimeout(120_000);
    await makeWorld({ page, browser });
  });
  for (const screen of screens.filter((it) => partOf(it) === wanted)) {
    const { route, name } = screen;
    test(`${route}${name === undefined ? "" : `, ${name}`}`, ({ browser }) =>
      look(browser, screen));
  }
}
