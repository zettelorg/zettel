import { expect, type Page, test } from "@playwright/test";

import { upload, write } from "./public-links-page.ts";
import { makeDatabase } from "./support/databases.ts";
import { makePage, pageAddress, teamSpace } from "./support/pages.ts";
import { arrive, joinAsReader, picture, text } from "./view-stays-page.ts";

/**
 * **What somebody types is in the text, also if they have come into it with the keyboard alone.** Before the first block
 * each engine does something else with a letter: one makes a line of it, and one drops it. So this runs in each.
 */

/** Goes from the last thing above the text into it, with the key Tab. */
export async function tabIntoText(page: Page): Promise<void> {
  await expect(text(page)).not.toBeFocused();
  await page.evaluate(`(() => {
    const at = document.querySelector(".ProseMirror");
    const stops = [...document.querySelectorAll("main :is(button, a[href], input, textarea, [tabindex], [contenteditable=true])")]
      .filter((one) => one.tabIndex >= 0 && !one.disabled && one.getClientRects().length > 0);
    const before = stops.filter((one) => one.compareDocumentPosition(at) & Node.DOCUMENT_POSITION_FOLLOWING && !one.contains(at));
    before.at(-1).focus({ preventScroll: true });
  })()`);
  // Safari's Tab leaves out buttons and links, but where it is on one it goes on from there.
  await page.keyboard.press("Tab");
  await expect(text(page)).toBeFocused();
}

/** What each block says, as the editor has it: what is drawn in the place of a text says more or less. */
const said = (page: Page): Promise<string[]> =>
  page.evaluate(
    'document.querySelector(".ProseMirror").editor.state.doc.children.map((one) => one.textContent)',
  );

interface Beginning {
  with: string;
  markdown: string;
  /** Which block has the letters then, and how it reads. */
  then: [number, string | RegExp];
}

const REST = "\n\nSecond.\n\nThird.";

const BEGINNINGS: Beginning[] = [
  { with: "a line", markdown: "First.", then: [0, "QRFirst."] },
  { with: "bold words", markdown: "**First**.", then: [0, "QRFirst."] },
  { with: "a heading", markdown: "# Head", then: [0, "QRHead"] },
  { with: "a task", markdown: "- [ ] Task", then: [0, "QRTask"] },
  {
    with: "a toggle",
    markdown: "<details><summary>More</summary>\n\nInside\n\n</details>",
    then: [0, "QRMore"],
  },
  { with: "code", markdown: "```js\nlet a;\n```", then: [0, "QRlet a;"] },
  {
    with: "a table",
    markdown: "| Who | What |\n| --- | --- |\n| Ana | Milk |",
    then: [0, /^QRWho/],
  },
  { with: "a divider", markdown: "---", then: [1, "QRSecond."] },
  { with: "the headings", markdown: "[TOC]", then: [1, "QRSecond."] },
  { with: "a diagram", markdown: "```mermaid\ngraph TD; A-->B\n```", then: [1, "QRSecond."] },
  { with: "a formula of its own", markdown: "```math\nx^2\n```", then: [1, "QRSecond."] },
  { with: "a page", markdown: "[Other](zettel:page/OTHER)", then: [1, "QRSecond."] },
  { with: "a picture", markdown: "![A lake](zettel:file/PICTURE)", then: [1, "QRSecond."] },
  { with: "a database", markdown: '[Rows](zettel:page/ROWS "database")', then: [1, "QRSecond."] },
];

export function firstPlaces(): void {
  test.use({ actionTimeout: 15_000, navigationTimeout: 20_000 });
  const typed = async (page: Page) => {
    await tabIntoText(page);
    await page.keyboard.type("QR");
    await expect.poll(async () => (await said(page)).join()).toContain("QR");
    await expect(text(page)).toContainText("QR");
    return said(page);
  };
  const made = async (page: Page) => {
    await arrive(page);
    const space = { in: "space", space_id: await teamSpace(page, "General") } as const;
    return { space, id: await makePage(page, "A page", space) };
  };
  const come = async (page: Page, id: string) => {
    await page.goto(pageAddress(id));
    await expect(text(page)).toHaveAttribute("contenteditable", "true");
  };

  test("what is typed is in the first place for it, whatever the page begins with", async ({
    page,
  }) => {
    test.setTimeout(90_000);
    const { space, id } = await made(page);
    const photo = await upload(page, id, "photo.png", picture(60, 30), "image/png");
    const other = await makePage(page, "Other", space);
    const rows = await makeDatabase(page, { title: "Rows", space_id: space.space_id }, [
      { title: "Row" },
    ]);
    for (const beginning of BEGINNINGS) {
      await test.step(beginning.with, async () => {
        const markdown = beginning.markdown
          .replace("PICTURE", photo)
          .replace("OTHER", other)
          .replace("ROWS", rows);
        // One for each: what was typed on the last one can still be on its way.
        const begun = await makePage(page, `With ${beginning.with}`, space);
        await write(page, begun, markdown + REST);
        await come(page, begun);
        await expect(text(page)).toContainText("Third.");
        const before = await said(page);
        const now = await typed(page);
        const [at, says] = beginning.then;
        expect.soft(now[at], beginning.with).toMatch(says);
        expect.soft(now.toSpliced(at, 1), beginning.with).toEqual(before.toSpliced(at, 1));
      });
    }
  });

  test("an empty page takes it as its first line", async ({ page }) => {
    const { id } = await made(page);
    await come(page, id);
    expect(await typed(page)).toEqual(["QR"]);
  });

  test("a folded heading takes it, and stays folded", async ({ page }) => {
    const { id } = await made(page);
    await write(page, id, "# Head\n\nBelow.\n\n# Next");
    await come(page, id);
    await text(page).getByText("Head").hover();
    await text(page).getByRole("button", { name: "Show what is below" }).first().click();
    await expect(text(page).getByText("Below.")).toBeHidden();
    await page.reload();
    await expect(text(page).getByText("Next")).toBeVisible();
    expect(await typed(page)).toEqual(["QRHead", "Below.", "Next"]);
    await expect(text(page).getByText("Below.")).toBeHidden();
  });

  test("the place where somebody was is theirs still", async ({ page }) => {
    const { id } = await made(page);
    await write(page, id, `First.${REST}`);
    await come(page, id);
    await text(page).getByText("Second.").click();
    await page.keyboard.press("End");
    await page.evaluate("document.activeElement.blur()");
    await tabIntoText(page);
    await page.keyboard.type("QR");
    await expect(text(page).getByText("Second.QR")).toBeVisible();
  });

  test("whoever may only read has no caret", async ({ page, browser }) => {
    const { id } = await made(page);
    await write(page, id, `First.${REST}`);
    const reader = await joinAsReader(page, browser, pageAddress(id));
    await reader.goto(pageAddress(id));
    await expect(text(reader)).toContainText("Third.");
    await text(reader).focus();
    await reader.keyboard.type("QR");
    expect(
      await reader.evaluate(
        "getSelection().rangeCount === 0 || !document.querySelector('.ProseMirror').isContentEditable",
      ),
    ).toBe(true);
    await expect(text(reader)).not.toContainText("QR");
    await reader.context().close();
  });
}
