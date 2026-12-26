import { expect, test } from "@playwright/test";

import { blocks, lines, menu, openPage, paste, shown } from "./blocks-page.ts";
import { expectFits } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";

/** Everything one person does with the blocks of a page. */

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

test("on a phone nothing is wider than the screen, and a block reads from its own side", async ({
  page,
}) => {
  // The page is made where the sidebar is a column: on a phone the button for it is in a drawer.
  await openPage(page);
  await page.setViewportSize({ width: 390, height: 844 });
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
