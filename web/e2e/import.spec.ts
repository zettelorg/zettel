import { expect, test, type Page } from "@playwright/test";

import {
  at,
  call,
  claim,
  expectFits,
  itemsIn,
  newPerson,
  read,
  signIn,
  workspaceId,
} from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";
import { join, ownSpace, row } from "./support/pages.ts";
import { slowProxy } from "./support/slow-proxy.ts";
import { asFile, losing, trilium } from "./support/trilium-export.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const ben = { name: "Ben", email: "ben@example.org", password: "tr0ub4dor and three more" };

const W = "/api/workspaces/{workspace_id}";
const SCREEN = "/w/family/settings/import";

// Each test goes on where the last one ended, so after a failure the rest would say nothing.
test.describe.configure({ mode: "serial" });

const step = (page: Page, name: string | RegExp) => page.getByRole("heading", { level: 2, name });
const fileInput = (page: Page) => page.getByLabel("The ZIP file of the export");

/** Gives up the upload that waits on the screen, which takes a question. */
async function discard(page: Page): Promise<void> {
  await page.getByRole("button", { name: "Discard…" }).click();
  const question = page.getByRole("alertdialog", { name: "Discard this upload?" });
  await expect(question).toContainText("To import it later it has to be uploaded again");
  await question.getByRole("button", { name: "Discard upload" }).click();
  await expect(step(page, "This upload was discarded")).toBeFocused();
}

/** Opens the import screen and hands the export over. */
async function upload(page: Page, name: string, buffer: Buffer): Promise<void> {
  await page.goto(SCREEN);
  await fileInput(page).setInputFiles(asFile(name, buffer));
}

test("1. the screen says how the export is made, and refuses a file that is no ZIP before sending it", async ({
  page,
}) => {
  await claim(page, ana, "Family");
  await page.goto(SCREEN);
  await expect(page.getByRole("heading", { level: 1, name: "Import" })).toBeVisible();
  await expect(step(page, "Start with an export")).toBeVisible();
  const sent: string[] = [];
  page.on("request", (request) => {
    if (request.method() === "POST") sent.push(request.url());
  });
  await fileInput(page).setInputFiles({
    name: "notes.zip",
    mimeType: "application/zip",
    buffer: Buffer.from("%PDF-1.7 this is no archive"),
  });
  await expect(page.getByRole("alert")).toContainText("“notes.zip” is not a ZIP file.");
  expect(sent).toEqual([]);
  await expectFits(page);
  await expectAccessible(page);
  await page.setViewportSize({ width: 390, height: 844 });
  await expectFits(page);
  await expectAccessible(page);
});

test("2. an upload whose answer is late says that it waits, and when it is stopped the export that the server has is shown", async ({
  browser,
}) => {
  const line = await slowProxy();
  const page = await newPerson(browser, { baseURL: line.origin });
  await signIn(page, ana);
  const workspace = await workspaceId(page, "family");
  // The server has the file at once. Its answer is on the way, and never arrives.
  line.hold(`/api/workspaces/${workspace}/imports?name=notes.zip`);
  await upload(page, "notes.zip", trilium());
  await expect(step(page, "Uploading “notes.zip”")).toBeVisible();
  await expect(
    page.getByText("All of it has gone. Waiting for the server to say that it has the file."),
  ).toBeVisible();
  await expectAccessible(page);
  await page.getByRole("button", { name: "Stop upload" }).click();
  // Stopping is not discarding: the server had all of it, so the screen asks, and shows what
  // waits there instead of saying that the upload came to nothing.
  await expect(step(page, "What will be imported")).toBeFocused({ timeout: 30_000 });
  await expect(page.getByText("did not finish")).toHaveCount(0);
  await page.context().close();
  await line.close();
});

test("3. an export is read, reported with numbers that add up, imported, and its pages are there", async ({
  page,
}) => {
  await signIn(page, ana);
  // The server had all of the upload that the second test stopped, so it waits here.
  await page.goto(SCREEN);
  await expect(step(page, "What will be imported")).toBeVisible();
  await discard(page);

  await upload(page, "notes.zip", trilium());
  await expect(step(page, "What will be imported")).toBeFocused({ timeout: 30_000 });
  await expect(page.getByText("holds 4 notes.")).toBeVisible();
  await expect(page.getByText("These numbers do not add up")).toHaveCount(0);
  // Three text notes become pages. The note map is left out.
  const types = page.getByRole("table", { name: "Notes of the export by their type" });
  const counts = (type: RegExp) => types.getByRole("row", { name: type }).getByRole("cell");
  await expect(counts(/^Text notes/)).toHaveText(["3", "0"]);
  await expect(counts(/^Note maps/)).toHaveText(["0", "1"]);
  await expect(counts(/^All notes/)).toHaveText(["3", "1"]);
  // Why notes are left out comes in numbers. The notes themselves are folded away until asked for.
  await expect(
    page.getByRole("list", { name: "How many are left out for each reason" }).getByRole("listitem"),
  ).toHaveText([/nothing that could hold a note of this type.*1$/]);
  const left = page.getByRole("list", { name: "Notes that are left out" });
  await expect(left).toHaveCount(0);
  await page.getByRole("button", { name: "Show the 1 note one by one" }).click();
  await expect(left.getByRole("listitem")).toHaveText([
    /Family.*nothing that could hold a note of this type/,
  ]);
  const labels = page.getByRole("list", { name: "Labels of the export" });
  // `mapType` has a value: it is not offered.
  await expect(labels.getByRole("listitem")).toHaveText([/todo.*2 pages/, /recipe.*1 page/]);
  await expectFits(page);
  await expectAccessible(page);

  await labels.getByRole("checkbox", { name: "recipe" }).click();
  await page.getByRole("button", { name: "Import 3 pages with 1 tag" }).click();
  await expect(step(page, "Your notes are here")).toBeVisible({ timeout: 60_000 });
  const became = page.getByRole("heading", { name: "What became of the notes" }).locator("..");
  await expect(became.locator("dd")).toHaveText(["3", "1", "4"]);
  await expect(page.getByText("These numbers do not add up")).toHaveCount(0);
  await expectFits(page);
  await expectAccessible(page);

  await page.getByRole("link", { name: "“Imported from Trilium”" }).click();
  await expect(
    page.getByRole("heading", { level: 1, name: "Imported from Trilium" }),
  ).toBeVisible();
  await row(page, "Imported from Trilium").press("ArrowRight");
  await row(page, "Journal").press("ArrowRight");
  await row(page, "Tuesday").click();
  const tags = page.getByRole("region", { name: "Tags" }).getByRole("listitem");
  await expect(tags).toHaveText(["todo"]);
  await expect(page.getByText("Bread")).toBeVisible();
});

test("4. an import goes on when its window is closed, and the result waits on the screen", async ({
  browser,
}) => {
  const first = await newPerson(browser);
  await signIn(first, ana);
  // One note is new. The other three have come with the first import.
  await upload(first, "again.zip", trilium("html", "Wednesday"));
  await expect(step(first, "What will be imported")).toBeVisible({ timeout: 30_000 });
  await expect(first.getByText("Notes that are here already").locator("..")).toContainText("3");
  await first.getByRole("button", { name: /^Import 1 page/ }).click();
  await expect(step(first, /^Importing|^Your notes/)).toBeVisible();
  await first.context().close();

  const second = await newPerson(browser);
  await signIn(second, ana);
  await second.goto(SCREEN);
  await second.getByRole("link", { name: /again\.zip/ }).click();
  await expect(step(second, "Your notes are here")).toBeVisible({ timeout: 60_000 });
  // None is made twice: pages, those that were here, those that are left out, all.
  const became = second.getByRole("heading", { name: "What became of the notes" }).locator("..");
  await expect(became.locator("dd")).toHaveText(["1", "3", "1", "5"]);
  await second.context().close();
});

test("5. an export in Markdown is refused in words that say what to do, and changes nothing", async ({
  page,
}) => {
  await signIn(page, ana);
  await upload(page, "markdown.zip", trilium("markdown"));
  await expect(step(page, "This export is in Markdown")).toBeVisible({ timeout: 30_000 });
  await expect(
    page.getByText("Nothing was imported, and nothing in the workspace was changed."),
  ).toBeVisible();
  await page.getByRole("button", { name: "Choose another file" }).click();
  await expect(step(page, "Start with an export")).toBeFocused();
});

test("6. a long report scrolls beside the sidebar, and one that is discarded imports nothing", async ({
  page,
}) => {
  await signIn(page, ana);
  const pagesBefore = await call(page, `GET ${W}/tree`, {
    path: { workspace_id: await workspaceId(page, "family") },
  });
  await upload(page, "third.zip", losing());
  await expect(step(page, "What will be imported")).toBeVisible({ timeout: 30_000 });
  // Each line of what is lost has a word for a screen reader alone, also below the end of the window.
  await page.setViewportSize({ width: 1280, height: 480 });
  await expect(page.getByText(/^\d+× times/).last()).not.toBeInViewport();
  await expectFits(page);

  // A line opens to the notes that it is about, with what was there, which nobody can press.
  await page.setViewportSize({ width: 1280, height: 800 });
  const line = page.getByRole("button", { name: /^Links whose address is not safe/ });
  await line.click();
  const about = page.getByRole("list", { name: /^Notes that this is about: Links whose/ });
  await expect(about).toContainText("Clipped");
  await expect(about).toContainText("javascript:void 0");
  await expect(about.getByRole("link")).toHaveCount(0);
  await expectFits(page);
  await expectAccessible(page);
  await line.click();
  await expect(about).toHaveCount(0);

  await discard(page);
  const pagesAfter = await call(page, `GET ${W}/tree`, {
    path: { workspace_id: await workspaceId(page, "family") },
  });
  expect(pagesAfter.body).toEqual(pagesBefore.body);
});

test("7. an admin sees that somebody imports and how much, can discard it, and learns nothing of what it is about", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  const workspace_id = await workspaceId(page, "family");
  const bens = await join(page, browser, ben, "member");
  await upload(bens, "My diagnosis.zip", trilium("html", "Thursday"));
  await expect(step(bens, "What will be imported")).toBeVisible({ timeout: 30_000 });
  await expect(bens.getByText("“My diagnosis.zip” holds")).toBeVisible();

  // What the server tells the admin, whatever the screen makes of it.
  const all = await call(page, `GET ${W}/imports`, { path: { workspace_id } });
  const listed = itemsIn(all.body);
  const theirs = listed.find((entry) => at(at(entry, "by"), "display_name") === "Ben");
  const import_id = read(theirs, "id");
  const one = await call(page, `GET ${W}/imports/{import_id}`, {
    path: { workspace_id, import_id },
  });
  const items = await call(page, `GET ${W}/imports/{import_id}/items`, {
    path: { workspace_id, import_id },
    query: { state: "skipped" },
  });
  const told = JSON.stringify([theirs, one.body, items.body]);
  for (const word of ["diagnosis", "Thursday", "Family tree", "recipe"]) {
    expect(told, word).not.toContain(word);
  }
  const start = await call(page, `POST ${W}/imports/{import_id}/start`, {
    path: { workspace_id, import_id },
    body: {
      parent: { in: "space", space_id: await ownSpace(page) },
      tags: [],
      unlinked_attachments: "append",
    },
  });
  expect(read(start.body, "code")).toBe("not_your_import");

  await page.goto(SCREEN);
  await page.getByRole("link", { name: /^An import of Ben/ }).click();
  await expect(step(page, "An export of Ben waits to be imported")).toBeVisible();
  const screen = page.getByRole("main");
  await expect(screen).toContainText("It is not yours.");
  // Five notes, of which the note map is left out, and no file.
  await expect(screen.locator("dd")).toHaveText(["5", "4", "1", "0"]);
  for (const word of ["diagnosis", "Thursday", "Family tree", "recipe", "todo"]) {
    await expect(screen, word).not.toContainText(word);
  }
  await expect(page.getByRole("button", { name: /^Import / })).toHaveCount(0);
  await expectFits(page);
  await expectAccessible(page);

  await page.getByRole("button", { name: "Discard…" }).click();
  const question = page.getByRole("alertdialog", { name: "Discard the upload of Ben?" });
  await question.getByRole("button", { name: "Discard upload" }).click();
  await expect(step(page, "An upload of Ben was discarded")).toBeFocused();
  // Ben is told so on the screen that waited for him.
  await bens.reload();
  await expect(step(bens, "This upload was discarded")).toBeVisible();
  await bens.context().close();
});
