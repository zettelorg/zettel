import { expect, test, type Browser, type Locator, type Page } from "@playwright/test";

import {
  call,
  claim,
  expectFits,
  fillAccount,
  newPerson,
  pathOf,
  read,
  workspaceId,
} from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";

/**
 * Everything a person does with the blocks of a page. It runs against the page of the app, in the
 * image. Until a page has its text it runs on the editor's own page of a development server:
 *
 *   ZETTEL_EDITOR_PAGE='http://127.0.0.1:5227/__gallery?view=editor&page=empty' playwright test blocks
 *
 * That page keeps its document in the tab, so there every test starts with an empty page; in the app
 * every test makes a page of its own.
 */
const TEST_PAGE = process.env["ZETTEL_EDITOR_PAGE"];

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

let claimed = false;

/** Opens an empty page and puts the caret in it. `room` lets a second tab edit the same page. */
async function openPage(page: Page, room?: string): Promise<Locator> {
  if (TEST_PAGE !== undefined) {
    await page.goto(room === undefined ? TEST_PAGE : `${TEST_PAGE}&room=${room}`);
  } else if (!claimed) {
    await claim(page, ana, "Family");
    claimed = true;
    await page.getByRole("button", { name: "New page", exact: true }).click();
  } else {
    await page.goto("/");
    await page.getByRole("button", { name: "New page", exact: true }).click();
  }
  const text = page.getByRole("textbox", { name: "Page text" });
  await expect(text).toBeVisible();
  await text.click();
  return text;
}

/** A second tab of the same browser on the page that `first` shows. */
async function openSame(first: Page, room: string): Promise<Page> {
  const second = await first.context().newPage();
  await second.goto(TEST_PAGE === undefined ? first.url() : `${TEST_PAGE}&room=${room}`);
  await expect(second.getByRole("textbox", { name: "Page text" })).toBeVisible();
  return second;
}

const bob = { name: "Bob", email: "bob@example.org", password: "tr0ub4dor and three more" };

/**
 * Somebody who may only read the page that `first` shows. On the editor's own page that is a tab
 * that opens the same document as a reader; in the app it is Bob, whom Ana lets view her page.
 */
async function openAsReader(browser: Browser, first: Page, room: string): Promise<Page> {
  if (TEST_PAGE !== undefined) {
    const reader = await first.context().newPage();
    await reader.goto(`${TEST_PAGE}&room=${room}&level=view`);
    await expect(reader.getByRole("textbox", { name: "Page text" })).toBeVisible();
    return reader;
  }
  const workspace_id = await workspaceId(first, "family");
  const invite = await call(first, "POST /api/workspaces/{workspace_id}/invites", {
    path: { workspace_id },
    body: { role: "member", label: "Bob", lifetime: "week" },
  });
  const reader = await newPerson(browser);
  await reader.goto(pathOf(read(invite.body, "link", "url")));
  await fillAccount(reader, bob);
  await reader.getByRole("button", { name: "Create account and join" }).click();
  await first.getByRole("button", { name: "Share" }).click();
  const dialog = first.getByRole("dialog", { name: /^Share/ });
  await dialog.getByRole("textbox", { name: "Add people or groups" }).fill("bob");
  await dialog.getByRole("button", { name: "Add Bob" }).click();
  await expect(dialog.getByRole("combobox", { name: "Access for Bob" })).toHaveText(/Can view/);
  await first.keyboard.press("Escape");
  await reader.goto(first.url());
  await expect(reader.getByRole("textbox", { name: "Page text" })).toBeVisible();
  return reader;
}

const blocks = (page: Page) => page.locator(".ProseMirror > .blk");

/** A word as an input method composes it: first as a draft in the text, then for good. */
async function compose(page: Page, word: string): Promise<void> {
  const input = await page.context().newCDPSession(page);
  await input.send("Input.imeSetComposition", { text: word, selectionStart: 1, selectionEnd: 1 });
  await input.send("Input.insertText", { text: word });
}

/** What the page shows, block by block: the kind, unless it is a paragraph, and the text. */
async function shown(page: Page): Promise<string[]> {
  const all = await blocks(page).all();
  return Promise.all(
    all.map(async (block) => {
      const kind =
        (await block.getAttribute("data-kind")) ?? (await block.getAttribute("data-block"));
      const text = (await block.locator(".blk-text, code").allTextContents()).join("");
      return kind === "paragraph" ? text : `${kind ?? ""}:${text}`;
    }),
  );
}

/**
 * Pastes as a browser does when something was copied in another program. The page runs this as text:
 * these tests are compiled without the types of a browser.
 */
const paste = (page: Page, html: string, plain: string): Promise<unknown> =>
  page.evaluate(`(() => {
    const data = new DataTransfer();
    data.setData("text/html", ${JSON.stringify(html)});
    data.setData("text/plain", ${JSON.stringify(plain)});
    const text = document.querySelector('[role="textbox"][aria-label="Page text"]');
    text.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true }));
  })()`);

const menu = (page: Page) => page.getByRole("listbox", { name: "Blocks" });

async function lines(page: Page, ...texts: string[]): Promise<void> {
  for (const [index, text] of texts.entries()) {
    if (index > 0) await page.keyboard.press("Enter");
    await page.keyboard.type(text);
  }
}

test("a block is asked for with a slash, found by typing, and one undo takes it back", async ({
  page,
}) => {
  await openPage(page);
  await page.keyboard.type("/");
  await expect(menu(page)).toBeVisible();
  await expect(menu(page).getByRole("option").first()).toHaveAccessibleName(/Text/);
  await page.keyboard.type("head");
  await expect(menu(page).getByRole("option")).toHaveCount(3);
  await page.keyboard.press("ArrowDown");
  await expect(menu(page).getByRole("option", { selected: true })).toHaveAccessibleName(
    /Heading 2/,
  );
  await page.keyboard.press("Enter");
  await expect(menu(page)).toBeHidden();
  // The caret is in the heading: typing goes on at once.
  await page.keyboard.type("Plan");
  expect(await shown(page)).toEqual(["heading:Plan"]);
  await expect(blocks(page).first()).toHaveAttribute("aria-level", "2");

  await page.keyboard.press("Enter");
  await page.keyboard.type("/quote");
  await page.keyboard.press("Enter");
  expect(await shown(page)).toEqual(["heading:Plan", "quote:"]);
  await page.keyboard.press("ControlOrMeta+z");
  expect(await shown(page)).toEqual(["heading:Plan", "/quote"]);
  await page.keyboard.press("Escape");
  await expectAccessible(page);
});

test("Markdown at the start of a line makes the block, and a to-do is ticked by box and by key", async ({
  page,
}) => {
  await openPage(page);
  await lines(page, "# Title", "- point", "");
  await page.keyboard.type("[] milk");
  expect(await shown(page)).toEqual(["heading:Title", "bulleted:point", "todo:milk"]);
  const box = page.getByRole("checkbox", { name: "Done" });
  await expect(box).not.toBeChecked();
  await box.click();
  await expect(box).toBeChecked();
  // The click left the caret in the text.
  await page.keyboard.type("!");
  expect((await shown(page))[2]).toBe("todo:milk!");
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(box).not.toBeChecked();
  await page.keyboard.press("Enter");
  // Three dashes are a divider once the line ends: "---" may be the start of something else.
  await page.keyboard.type("---");
  expect((await shown(page)).slice(3)).toEqual(["todo:---"]);
  await page.keyboard.press("Enter");
  expect((await shown(page)).slice(3)).toEqual(["divider:", "todo:"]);
});

test("whole blocks are chosen, moved, copied and deleted with the keyboard alone", async ({
  page,
}) => {
  await openPage(page);
  await lines(page, "one", "two", "three");
  await page.keyboard.press("Escape");
  await expect(blocks(page).nth(2)).toHaveClass(/is-selected/);
  await page.keyboard.press("Shift+ArrowUp");
  await expect(blocks(page).nth(1)).toHaveClass(/is-selected/);
  await page.keyboard.press("ControlOrMeta+Shift+ArrowUp");
  expect(await shown(page)).toEqual(["two", "three", "one"]);
  await page.keyboard.press("ControlOrMeta+d");
  expect(await shown(page)).toEqual(["two", "three", "two", "three", "one"]);
  await page.keyboard.press("Delete");
  expect(await shown(page)).toEqual(["two", "three", "one"]);
  // One undo for each of them, however fast one followed the other.
  await page.keyboard.press("ControlOrMeta+z");
  expect(await shown(page)).toEqual(["two", "three", "two", "three", "one"]);
  await page.keyboard.press("ControlOrMeta+z");
  expect(await shown(page)).toEqual(["two", "three", "one"]);
  await page.keyboard.press("ControlOrMeta+Shift+z");
  // The menu of a block opens from the keyboard too, and gives the focus back.
  await page.keyboard.press("ControlOrMeta+/");
  await page.getByRole("menuitem", { name: /^Turn into/ }).click();
  await page.getByRole("menuitem", { name: /^To-do list/ }).click();
  expect((await shown(page)).filter((line) => line.startsWith("todo:"))).toHaveLength(2);
  await expect(page.getByRole("textbox", { name: "Page text" })).toBeFocused();
});

test("a block is dragged by its handle, with its children, to where the line shows", async ({
  page,
}) => {
  await openPage(page);
  await lines(page, "first", "parent", "");
  await page.keyboard.press("Tab");
  await page.keyboard.type("child");
  await page.keyboard.press("Enter");
  await page.keyboard.press("Shift+Tab");
  await page.keyboard.type("last");
  expect(await shown(page)).toEqual(["first", "parent", "child", "last"]);

  await blocks(page).nth(1).hover();
  const grip = page.getByRole("button", { name: "Block actions" });
  await expect(grip).toBeVisible();
  await grip.hover();
  await page.mouse.down();
  const top = await blocks(page).nth(0).boundingBox();
  if (!top) throw new Error("The first block is not drawn");
  await page.mouse.move(top.x + 80, top.y + 40, { steps: 3 });
  await page.mouse.move(top.x + 80, top.y + 2, { steps: 6 });
  await expect(page.locator("[data-drop-line]")).toBeVisible();
  // No menu while the button is held: it would be in the way of the drop.
  await expect(page.getByRole("menu")).toBeHidden();
  await page.mouse.up();
  await expect(page.locator("[data-drop-line]")).toBeHidden();
  expect(await shown(page)).toEqual(["parent", "child", "first", "last"]);
  await expect(blocks(page).nth(1)).toHaveCSS("padding-left", /^(?!0px)/);
  await page.keyboard.press("ControlOrMeta+z");
  expect(await shown(page)).toEqual(["first", "parent", "child", "last"]);

  // The "+" of the handle adds a line below the block and its children, and asks what it is to be.
  await blocks(page).nth(1).hover();
  await page.getByRole("button", { name: "Add a block below" }).click();
  await expect(menu(page)).toBeVisible();
  await page.keyboard.type("callout");
  await page.keyboard.press("Enter");
  expect(await shown(page)).toEqual(["first", "parent", "child", "callout:", "last"]);
});

test("marked text is formatted from the bar and by keys, and a link takes only an address", async ({
  page,
}) => {
  await openPage(page);
  await page.keyboard.type("read the docs");
  for (let step = 0; step < 4; step++) await page.keyboard.press("Shift+ArrowLeft");
  const bar = page.getByRole("toolbar", { name: "Formatting" });
  await expect(bar).toBeVisible();
  await bar.getByRole("button", { name: "Bold" }).click();
  await expect(bar.getByRole("button", { name: "Bold" })).toHaveAttribute("aria-pressed", "true");
  await expect(blocks(page).first().locator("strong")).toHaveText("docs");
  await page.keyboard.press("ControlOrMeta+i");
  await expect(blocks(page).first().locator("em")).toHaveText("docs");

  await page.keyboard.press("ControlOrMeta+k");
  const address = page.getByRole("textbox", { name: "Address" });
  await expect(address).toBeFocused();
  await address.fill("javascript:alert(1)");
  await page.keyboard.press("Enter");
  await expect(page.getByText(/A link cannot lead there/)).toBeVisible();
  await address.fill("example.org/docs");
  await page.keyboard.press("Enter");
  const link = blocks(page).first().locator("a");
  await expect(link).toHaveAttribute("href", "https://example.org/docs");
  await expect(link).toHaveAttribute("rel", /noopener/);
  // The focus is in the text again, and the caret in the link shows where it leads.
  await page.keyboard.press("ArrowLeft");
  await expect(page.getByRole("toolbar", { name: "Link" })).toContainText("example.org/docs");
  await expectAccessible(page);
  await page.getByRole("button", { name: "Remove link" }).click();
  await expect(blocks(page).first().locator("a")).toHaveCount(0);
});

test("code is highlighted by a part of the app that is fetched when the page first has code", async ({
  page,
}) => {
  const fetched: string[] = [];
  page.on("request", (request) => {
    if (/tokenizer/i.test(request.url())) fetched.push(request.url());
  });
  await openPage(page);
  await page.keyboard.type("no code yet");
  expect(fetched).toEqual([]);
  await page.keyboard.press("Enter");
  await page.keyboard.type("```");
  await page.keyboard.type("let answer = 42;");
  const code = page.locator('[data-block="codeBlock"]');
  await code.getByRole("combobox", { name: "Language" }).click();
  await page.getByRole("option", { name: "Rust" }).click();
  await expect(code.locator("[class*=tok-]").first()).toBeVisible();
  expect(fetched.length).toBeGreaterThan(0);
  // Tab is a tab in code, and the text keeps its place.
  await code.locator("code").click();
  await page.keyboard.press("Home");
  await page.keyboard.press("Tab");
  await expect(code.locator("code")).toHaveText("\tlet answer = 42;");
  await expectAccessible(page);
});

test("a table is filled with Tab and changed from its menu", async ({ page }) => {
  await openPage(page);
  await page.keyboard.type("/table");
  await page.keyboard.press("Enter");
  const cells = page.locator(".ProseMirror table").locator("th, td");
  await expect(cells).toHaveCount(9);
  for (const heading of ["Code", "Meaning", "Browser"]) {
    await page.keyboard.type(heading);
    await page.keyboard.press("Tab");
  }
  await expect(cells.nth(1)).toHaveText("Meaning");
  for (let step = 0; step < 6; step++) await page.keyboard.press("Tab");
  await expect(cells).toHaveCount(12);
  await page.keyboard.press("ControlOrMeta+/");
  await page.getByRole("menuitem", { name: /^Table/ }).click();
  await page.getByRole("menuitem", { name: "Add column after" }).click();
  await expect(cells).toHaveCount(16);
  await page.keyboard.press("ControlOrMeta+z");
  await expect(cells).toHaveCount(12);
  await expectAccessible(page);
});

test("what is pasted from another program arrives as blocks", async ({ page }) => {
  await openPage(page);
  const html =
    '<meta charset="utf-8"><b style="font-weight:normal" id="docs-internal-guid-1">' +
    '<h2 dir="ltr"><span style="font-weight:700">Roadmap</span></h2>' +
    '<ul><li dir="ltr"><p dir="ltr"><span>ship</span></p></li></ul>' +
    '<p dir="ltr"><span style="font-style:italic">soon</span></p></b>';
  await paste(page, html, "Roadmap\nship\nsoon");
  expect(await shown(page)).toEqual(["heading:Roadmap", "bulleted:ship", "soon"]);
  await expect(blocks(page).nth(2).locator("em")).toHaveText("soon");
});

/** A picture of one red dot. */
const DOT = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==",
  "base64",
);

test("a picture is added from a file, and gets a description that is read instead of it", async ({
  page,
}) => {
  await openPage(page);
  await page.keyboard.type("/image");
  const chooser = page.waitForEvent("filechooser");
  await page.keyboard.press("Enter");
  await (await chooser).setFiles({ name: "dot.png", mimeType: "image/png", buffer: DOT });
  const picture = page.locator('[data-block="image"]');
  await expect(picture.getByRole("img")).toBeVisible();
  // There is a line below it to go on writing in, and the page is the same after the upload.
  expect(await shown(page)).toEqual(["image:", ""]);
  await picture.getByRole("img").click();
  const description = picture.getByRole("textbox", { name: "Description" });
  await description.fill("A red dot");
  await description.press("Enter");
  await expect(picture.getByRole("img", { name: "A red dot" })).toBeVisible();
  await expectAccessible(page);
});

test("undo goes on working after a picture, and redo brings the picture back with its file", async ({
  page,
}) => {
  await openPage(page);
  await page.keyboard.type("important text");
  await page.keyboard.press("Enter");
  await page.keyboard.type("/image");
  const chooser = page.waitForEvent("filechooser");
  await page.keyboard.press("Enter");
  await (await chooser).setFiles({ name: "dot.png", mimeType: "image/png", buffer: DOT });
  const picture = page.locator('[data-block="image"]');
  await expect(picture.getByRole("img")).toBeVisible();
  await blocks(page).last().click();
  await page.keyboard.type("after");
  // Undone step by step to before the picture: its file is no step in between that undo sticks at.
  await expect(async () => {
    await page.keyboard.press("ControlOrMeta+z");
    expect(await shown(page)).toEqual(["important text", "/image"]);
  }).toPass({ timeout: 10_000 });
  await expect(async () => {
    await page.keyboard.press("ControlOrMeta+Shift+z");
    expect(await shown(page)).toEqual(["important text", "image:", "after"]);
  }).toPass({ timeout: 10_000 });
  await expect(picture.getByRole("img")).toBeVisible();
});

test("a link to a page is asked for with two brackets and shows the title of the page", async ({
  page,
}) => {
  await openPage(page);
  await page.keyboard.type("see [[");
  const pages = page.getByRole("listbox", { name: "Pages" });
  await expect(pages).toBeVisible();
  const title = await pages.getByRole("option").first().locator("span.block").first().textContent();
  await page.keyboard.press("Enter");
  const link = page.locator(".ProseMirror a.page-link");
  await expect(link).toHaveText(title ?? "");
  await expect(link).toHaveAttribute("href", /.+/);
  await page.keyboard.type("for more");
  await expect(blocks(page).first()).toContainText("for more");
});

test("a word composed with an input method never opens a menu", async ({ page }) => {
  await openPage(page);
  const input = await page.context().newCDPSession(page);
  await input.send("Input.imeSetComposition", { text: "/", selectionStart: 1, selectionEnd: 1 });
  await input.send("Input.imeSetComposition", { text: "/か", selectionStart: 2, selectionEnd: 2 });
  await expect(menu(page)).toBeHidden();
  await input.send("Input.insertText", { text: "/か" });
  expect(await shown(page)).toEqual(["/か"]);
  await expect(menu(page)).toBeHidden();
});

test("a second person sees what the first does to a block, and loses nothing typed in it", async ({
  page,
}) => {
  await openPage(page, "pair");
  await lines(page, "shopping", "milk");
  const other = await openSame(page, "pair");
  await expect(blocks(other).nth(1)).toHaveText("milk");
  // Bob types in the block while Ana makes it a to-do and moves it up.
  await blocks(other).nth(1).locator(".blk-text").click();
  await other.keyboard.press("End");
  await other.keyboard.type(" and bread");
  await page.bringToFront();
  await page.keyboard.press("ControlOrMeta+/");
  await page.getByRole("menuitem", { name: /^Turn into/ }).click();
  await page.getByRole("menuitem", { name: /^To-do list/ }).click();
  await page.keyboard.press("ControlOrMeta+Shift+ArrowUp");
  for (const tab of [page, other]) {
    await expect.poll(() => shown(tab)).toEqual(["todo:milk and bread", "shopping"]);
  }
});

test("on a phone nothing is wider than the screen, and a block reads from its own side", async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await openPage(page);
  await page.keyboard.type("/table");
  await page.keyboard.press("Enter");
  for (const heading of ["Code", "Meaning", "What the browser does then"]) {
    await page.keyboard.type(heading);
    await page.keyboard.press("Tab");
  }
  // The line below the table.
  await blocks(page).last().click();
  await page.keyboard.type("/");
  const box = await menu(page).boundingBox();
  expect(box && box.x >= 0 && box.x + box.width <= 390).toBe(true);
  await page.keyboard.press("Escape");
  await page.keyboard.press("Backspace");
  await page.keyboard.type("[] مرحبا");
  const todo = blocks(page).filter({ hasText: "مرحبا" });
  await expect(todo).toHaveCSS("direction", "rtl");
  const [check, words] = await Promise.all([
    todo.getByRole("checkbox").boundingBox(),
    todo.locator(".blk-text").boundingBox(),
  ]);
  // The box stands where the line begins: on the right.
  expect(check && words && check.x > words.x).toBe(true);
  await expectFits(page);
  await expectAccessible(page);
});

test("a slash in a sentence is a slash, and one behind a word of a script without spaces asks", async ({
  page,
}) => {
  await openPage(page);
  await page.keyboard.type("1 / 2");
  await expect(menu(page)).toBeHidden();
  await page.keyboard.press("Enter");
  await page.keyboard.type("km / h");
  await page.keyboard.press("Enter");
  expect(await shown(page)).toEqual(["1 / 2", "km / h", ""]);
  await page.keyboard.type("and/or 1/2");
  await expect(menu(page)).toBeHidden();
  await page.keyboard.press("Enter");
  await page.keyboard.insertText("計画");
  await page.keyboard.type("/");
  await expect(menu(page)).toBeVisible();
  await page.keyboard.type("quote");
  await page.keyboard.press("Enter");
  expect((await shown(page)).slice(3)).toEqual(["計画", "quote:"]);
});

test("the first Ctrl+A takes the text of the block, and a typed address becomes a link", async ({
  page,
}) => {
  await openPage(page);
  await lines(page, "keep me", "replace me");
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.type("new");
  expect(await shown(page)).toEqual(["keep me", "new"]);
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.press("Escape");
  await expect(blocks(page).first()).toHaveClass(/is-selected/);
  await page.keyboard.press("Enter");

  await page.keyboard.type(" see https://example.org/docs and more");
  const link = blocks(page).last().locator("a");
  await expect(link).toHaveText("https://example.org/docs");
  await expect(link).toHaveAttribute("href", "https://example.org/docs");
  // Typed out again: " and more" is one undo, the link another, and the address stays as text.
  await page.keyboard.press("ControlOrMeta+z");
  await page.keyboard.press("ControlOrMeta+z");
  await expect(blocks(page).last().locator("a")).toHaveCount(0);
  await expect(blocks(page).last()).toContainText("https://example.org/docs");
});

test("a block is dragged past the edge of the screen, and the handle is there again afterwards", async ({
  page,
}) => {
  await openPage(page);
  await lines(page, ...Array.from({ length: 45 }, (_, index) => `line ${index}`));
  await blocks(page).first().scrollIntoViewIfNeeded();
  await blocks(page).nth(1).hover();
  const grip = page.getByRole("button", { name: "Block actions" });
  await grip.hover();
  await page.mouse.down();
  const height = page.viewportSize()?.height ?? 720;
  await page.mouse.move(400, 300, { steps: 4 });
  // Held at the lower edge, the page scrolls under the pointer until its end is in view.
  await page.mouse.move(400, height - 6, { steps: 4 });
  await expect(blocks(page).last()).toBeInViewport({ timeout: 15_000 });
  const last = await blocks(page).last().boundingBox();
  if (!last) throw new Error("The last block is not drawn");
  await page.mouse.move(400, last.y + last.height - 2, { steps: 3 });
  await expect(page.locator("[data-drop-line]")).toBeVisible();
  await page.mouse.up();
  const texts = await shown(page);
  expect(texts.slice(0, 2)).toEqual(["line 0", "line 2"]);
  expect(texts.at(-1)).toBe("line 1");
  // The handle comes back for the next block, and takes a click again.
  await blocks(page).nth(40).hover();
  await expect(grip).toBeVisible();
  await expect(grip.locator("..")).toHaveCSS("opacity", "1");
});

test("a menu and a bar stay with their text when the page scrolls", async ({ page }) => {
  await openPage(page);
  await lines(page, ...Array.from({ length: 45 }, (_, index) => `line ${index}`));
  await page.keyboard.press("Enter");
  await page.keyboard.type("/");
  const gap = async (floating: Locator) => {
    const [text, box] = await Promise.all([
      blocks(page).last().boundingBox(),
      floating.boundingBox(),
    ]);
    if (!text || !box) throw new Error("Not drawn");
    return Math.round(box.y - text.y);
  };
  const before = await gap(menu(page));
  await page.mouse.wheel(0, -120);
  await expect.poll(() => gap(menu(page))).toBe(before);
  // Scrolled out of view, the text takes its menu along: nothing floats over other lines.
  await page.mouse.wheel(0, -4000);
  await expect(menu(page)).toBeHidden();
});

test("dragging one of several chosen blocks moves all of them", async ({ page }) => {
  await openPage(page);
  await lines(page, "one", "two", "three", "four");
  await blocks(page).nth(1).locator(".blk-text").click();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Shift+ArrowDown");
  await blocks(page).nth(2).hover();
  await page.getByRole("button", { name: "Block actions" }).hover();
  await page.mouse.down();
  const top = await blocks(page).first().boundingBox();
  if (!top) throw new Error("The first block is not drawn");
  await page.mouse.move(top.x + 80, top.y + 40, { steps: 3 });
  await page.mouse.move(top.x + 80, top.y + 2, { steps: 6 });
  await page.mouse.up();
  expect(await shown(page)).toEqual(["two", "three", "one", "four"]);
  await page.keyboard.press("ControlOrMeta+z");
  expect(await shown(page)).toEqual(["one", "two", "three", "four"]);
});

test("a word composed with an input method does not write over chosen blocks", async ({ page }) => {
  await openPage(page);
  await lines(page, "one", "two", "three");
  await page.keyboard.press("Escape");
  await page.keyboard.press("Shift+ArrowUp");
  await expect(blocks(page).nth(1)).toHaveClass(/is-selected/);
  await compose(page, "日");
  const texts = await shown(page);
  expect(texts.join(" ")).toContain("one");
  expect(texts.join(" ")).toContain("two");
  expect(texts.join(" ")).toContain("three");
});

test("the field of a link writes to its text, wherever somebody else has pushed it meanwhile", async ({
  page,
}) => {
  await openPage(page, "link");
  await page.keyboard.type("read the docs");
  for (let step = 0; step < 4; step++) await page.keyboard.press("Shift+ArrowLeft");
  await page.keyboard.press("ControlOrMeta+k");
  const address = page.getByRole("textbox", { name: "Address" });
  await expect(address).toBeFocused();
  const other = await openSame(page, "link");
  // A click on the first letter puts the caret in front of it.
  await blocks(other)
    .first()
    .locator(".blk-text")
    .click({ position: { x: 1, y: 10 } });
  await other.keyboard.type("Please ");
  await page.bringToFront();
  await expect(blocks(page).first()).toContainText("Please read the docs");
  await address.fill("example.org/docs");
  await page.keyboard.press("Enter");
  for (const tab of [page, other]) {
    await expect(blocks(tab).first().locator("a")).toHaveText("docs");
  }
});

test("somebody who may only read can open a toggle and follow a link, and change nothing", async ({
  page,
  browser,
}) => {
  await openPage(page, "readers");
  await page.keyboard.type("[] milk");
  await page.keyboard.press("Enter");
  await page.keyboard.press("Backspace");
  await page.keyboard.type("> more");
  await page.keyboard.press("Enter");
  await page.keyboard.type("inside");
  const reader = await openAsReader(browser, page, "readers");
  await expect(blocks(reader)).toHaveCount(3);

  const box = reader.getByRole("checkbox", { name: "Done" });
  await box.click({ force: true });
  await expect(box).not.toBeChecked();
  await blocks(reader).first().hover();
  await expect(reader.getByRole("button", { name: "Block actions" })).toBeHidden();
  await blocks(reader).first().locator(".blk-text").click();
  await reader.keyboard.type("x");
  await reader.keyboard.press("ControlOrMeta+Enter");
  await blocks(reader).first().locator(".blk-text").dblclick();
  await expect(reader.getByRole("toolbar", { name: "Formatting" })).toBeHidden();
  // What changes nothing for anybody else still works: a toggle closes for this reader alone.
  await reader.getByRole("button", { name: "Show what is below" }).click();
  await expect(blocks(reader).nth(2)).toBeHidden();
  await expect(blocks(page).nth(2)).toBeVisible();
  for (const tab of [reader, page]) {
    expect(await shown(tab)).toEqual(["todo:milk", "toggle:more", "inside"]);
    await expect(tab.getByRole("checkbox", { name: "Done" })).not.toBeChecked();
  }
  await expectAccessible(reader);
});
