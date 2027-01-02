import { expect, type Locator, type Page } from "@playwright/test";

import { panel } from "./support/comments.ts";
import { call } from "./support/app.ts";
import { exchange, FIRST, line, MORE, OTHERS, path } from "./view-stays-others.ts";
import { block, COMMENTED, press, quote, text, TWO_FRAMES } from "./view-stays-page.ts";

/**
 * **What people do on a long page that is no wish to go elsewhere.** The caret stands in the first line, far out of sight,
 * whenever one of these is done: whoever gives the focus back to the text must not go there with it.
 *
 * A new menu, panel, button or field is one entry here. Each leaves the page so that the next can be done, in any order.
 */
export interface Deed {
  what: string;
  /** What the window shows while it is done. */
  at: (page: Page) => Locator;
  /** What has to be so before. */
  first?: (page: Page) => Promise<void>;
  /** Does it, and waits for what comes of it. */
  act: (page: Page) => Promise<void>;
  /** Puts things back, when nobody looks at the view any more. */
  after?: (page: Page) => Promise<void>;
  /**
   * The lines above become longer, shorter, more or fewer. The page is scrolled by that, and a browser scrolls by
   * whole pixels: the text can be off by a part of one then, and for nothing else.
   */
  reflows?: true;
  /** Whether a phone has it as well. */
  phone?: true;
}

const words = (page: Page) => text(page).getByText(COMMENTED, { exact: true });
const image = (page: Page) => block(page, "image").locator("img");
const code = (page: Page) => block(page, "codeBlock").first();
const toFold = (page: Page) =>
  text(page)
    .locator('> [data-kind="heading"]')
    .filter({ hasText: /^To fold/ });
const menu = (page: Page) => page.getByRole("menu");
const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });

const opened = (page: Page) => expect(menu(page).first()).toBeVisible();
const gone = async (page: Page) => {
  await expect(menu(page)).toHaveCount(0);
  await expect(text(page)).toBeFocused();
};

const openComments = async (page: Page) => {
  if (await panel(page).isVisible()) return;
  await page
    .getByRole("button", { name: /^Comments(,? \d|$)/ })
    .first()
    .click();
  await expect(panel(page)).toBeVisible();
};
export const closeComments = async (page: Page) => {
  if (!(await panel(page).isVisible())) return;
  await button(page, "Close the comments").click();
  await expect(panel(page)).toHaveCount(0);
};

/** Opens the menu of the block that is in the middle of the window. */
const handleOf = async (page: Page, thing: Locator) => {
  await thing.hover();
  await press(button(page, "Block actions"));
  await opened(page);
};

/** Marks the first word of a line, and waits for the bar over it. */
const markWord = async (page: Page, thing: Locator) => {
  await thing.dblclick({ position: { x: 12, y: 10 } });
  await expect(page.getByRole("toolbar", { name: "Formatting" })).toBeVisible();
};
const inBar = (page: Page, name: string) =>
  page.getByRole("toolbar", { name: "Formatting" }).getByRole("button", { name, exact: true });
const unmark = async (page: Page) => {
  await page.keyboard.press("ArrowRight");
  await expect(page.getByRole("toolbar", { name: "Formatting" })).toHaveCount(0);
};

export const DEEDS: Deed[] = [
  {
    what: "words with a comment are pressed",
    reflows: true,
    at: words,
    act: async (page) => {
      await press(words(page));
      await expect(panel(page)).toBeVisible();
    },
    after: closeComments,
    phone: true,
  },
  {
    what: "the comments are closed",
    reflows: true,
    at: quote,
    first: openComments,
    act: closeComments,
    phone: true,
  },
  {
    what: "a comment is answered",
    at: quote,
    first: openComments,
    act: async (page) => {
      const thread = panel(page).getByRole("article").first();
      await button(page, "Answer…").first().click();
      await expect(page.getByRole("textbox", { name: "Answer" })).toBeFocused();
      const said = `Those ${await thread.innerText()}`.length.toString();
      await page.keyboard.type(`Number ${said}`);
      await page.keyboard.press("Enter");
      await expect(thread).toContainText(`Number ${said}`);
      await expect(page.getByRole("textbox", { name: "Answer" })).toHaveCount(0);
    },
    after: closeComments,
  },
  {
    what: "a comment that was begun is given up with Escape",
    at: quote,
    first: openComments,
    act: async (page) => {
      await button(page, "Answer…").first().click();
      await expect(page.getByRole("textbox", { name: "Answer" })).toBeFocused();
      await page.keyboard.press("Escape");
      await expect(page.getByRole("textbox", { name: "Answer" })).toHaveCount(0);
    },
    after: closeComments,
  },
  {
    what: "the switcher is opened and closed",
    at: quote,
    act: async (page) => {
      await page.keyboard.press("ControlOrMeta+k");
      await expect(page.getByRole("dialog")).toBeVisible();
      await page.keyboard.press("Escape");
      await expect(page.getByRole("dialog")).toHaveCount(0);
      await expect(text(page)).toBeFocused();
    },
  },
  {
    what: "the menu of the page is opened and closed",
    at: quote,
    act: async (page) => {
      await press(button(page, "Page actions"));
      await opened(page);
      await page.keyboard.press("Escape");
      await expect(menu(page)).toHaveCount(0);
    },
    phone: true,
  },
  {
    what: "a page is not turned into a database after all",
    at: quote,
    act: async (page) => {
      await press(button(page, "Page actions"));
      await opened(page);
      await page.getByRole("menuitem", { name: "Turn into a database…" }).click();
      await expect(page.getByRole("alertdialog")).toBeVisible();
      await page.keyboard.press("Escape");
      await expect(page.getByRole("alertdialog")).toHaveCount(0);
    },
    phone: true,
  },
  {
    what: "the dialog for sharing is opened and closed",
    at: quote,
    act: async (page) => {
      await button(page, "Share").click();
      await expect(page.getByRole("dialog")).toBeVisible();
      await page.keyboard.press("Escape");
      await expect(page.getByRole("dialog")).toHaveCount(0);
    },
    phone: true,
  },
  {
    what: "the menu of a block is closed with Escape",
    at: quote,
    act: async (page) => {
      await handleOf(page, quote(page));
      await page.keyboard.press("Escape");
      await gone(page);
    },
  },
  {
    what: "the menu of a picture is closed with Escape",
    at: image,
    act: async (page) => {
      await handleOf(page, image(page));
      await page.keyboard.press("Escape");
      await gone(page);
    },
  },
  {
    what: "a block becomes another kind by its menu",
    at: line("b2"),
    act: async (page) => {
      await handleOf(page, line("b2")(page));
      await page.getByRole("menuitem", { name: "Turn into" }).click();
      await page.getByRole("menuitem", { name: "Quote" }).click();
      await gone(page);
    },
  },
  {
    what: "a picture gets its place by its menu",
    at: image,
    act: async (page) => {
      await handleOf(page, image(page));
      await page.getByRole("menuitem", { name: "Align" }).click();
      await page.getByRole("menuitem", { name: "Centre" }).click();
      await gone(page);
    },
  },
  {
    what: "a picture is described",
    at: image,
    act: async (page) => {
      await press(image(page));
      const field = page.getByRole("textbox", { name: "Description" });
      await field.fill("A lake in winter");
      await field.press("Enter");
      await expect(text(page)).toBeFocused();
      await field.click();
      await field.press("Escape");
      await expect(text(page)).toBeFocused();
    },
  },
  {
    what: "a picture gets its width by the keys",
    at: image,
    act: async (page) => {
      await press(image(page));
      const width = page.getByRole("slider", { name: "Width" });
      await width.press("ArrowLeft");
      await width.press("Escape");
      await expect(text(page)).toBeFocused();
    },
  },
  {
    what: "what is below a heading is folded and unfolded",
    at: toFold,
    act: async (page) => {
      const heading = toFold(page);
      const hidden = text(page).getByText("Line c1 of many");
      await heading.hover();
      await press(heading.getByRole("button", { name: "Show what is below" }));
      await expect(hidden).toBeHidden();
      await press(heading.getByRole("button", { name: "Show what is below" }));
      await expect(hidden).toBeVisible();
    },
  },
  {
    what: "code is copied with its button",
    at: code,
    act: async (page) => {
      await code(page).hover();
      await press(code(page).getByRole("button", { name: /^Cop/ }));
    },
  },
  {
    what: "code gets a language",
    at: code,
    act: async (page) => {
      const language = code(page).getByRole("combobox");
      await press(language);
      const other = (await language.innerText()).includes("Python") ? "JavaScript" : "Python";
      await page.getByRole("option", { name: other, exact: true }).click();
      await expect(page.getByRole("listbox")).toHaveCount(0);
      await expect(language).toContainText(other);
    },
  },
  {
    what: "a table gets a row by its menu",
    at: (page) => block(page, "table"),
    act: async (page) => {
      const rows = block(page, "table").getByRole("row");
      const before = await rows.count();
      await handleOf(page, block(page, "table").getByText("Milk"));
      await page.getByRole("menuitem", { name: "Table", exact: true }).click();
      await page.getByRole("menuitem", { name: "Add row below" }).click();
      await expect(rows).toHaveCount(before + 1);
      await gone(page);
    },
  },
  {
    what: "a word is made bold in the bar",
    at: line("b3"),
    act: async (page) => {
      await markWord(page, line("b3")(page));
      await press(inBar(page, "Bold"));
      await expect(text(page)).toBeFocused();
    },
    after: unmark,
  },
  {
    what: "the field for a link is closed with Escape",
    at: line("b4"),
    act: async (page) => {
      await markWord(page, line("b4")(page));
      await press(inBar(page, "Link"));
      await expect(page.getByRole("textbox", { name: /link|address/i })).toBeFocused();
      await page.keyboard.press("Escape");
      await expect(text(page)).toBeFocused();
    },
    after: unmark,
  },
  {
    what: "somebody comes back to the tab",
    at: quote,
    act: async (page) => {
      const other = await page.context().newPage();
      await other.goto("about:blank");
      await other.bringToFront();
      await other.close();
      await page.bringToFront();
    },
    phone: true,
  },
  {
    what: "the window loses the keyboard and gets it back",
    at: quote,
    act: async (page) => {
      await page.evaluate(
        "['blur', 'focus'].forEach((what) => { const at = document.activeElement; if (what === 'blur') at.blur(); else document.querySelector('.ProseMirror').focus({ preventScroll: true }); window.dispatchEvent(new Event(what)); })",
      );
    },
  },
  {
    what: "somebody else writes above, and takes it away",
    reflows: true,
    at: quote,
    act: async (page) => {
      await exchange(page, FIRST, FIRST + MORE);
      await expect(text(page)).toContainText("Somebody else has written");
      await exchange(page, FIRST + MORE, FIRST);
      await expect(text(page)).not.toContainText("Somebody else has written");
    },
    phone: true,
  },
  {
    what: "somebody else gives the page another title",
    reflows: true,
    at: quote,
    act: async (page) => {
      const field = page.getByRole("textbox", { name: "Title", exact: true });
      const long =
        "A long page with a title that needs more lines than one, whatever the window is like, and then some";
      const title = (await field.inputValue()) === long ? "A long page" : long;
      const named = await call(page, "PATCH /api/workspaces/{workspace_id}/pages/{page_id}", {
        path: await path(page),
        body: { title },
      });
      expect(named.status, JSON.stringify(named.body)).toBe(200);
      await expect(field).toHaveValue(title);
    },
    phone: true,
  },
  {
    what: "the connection goes and comes back",
    at: quote,
    act: async (page) => {
      await page.context().setOffline(true);
      await expect.poll(() => page.evaluate("navigator.onLine")).toBe(false);
      await page.context().setOffline(false);
      await expect.poll(() => page.evaluate("navigator.onLine")).toBe(true);
    },
  },
  {
    what: "the window becomes narrow and wide again",
    reflows: true,
    at: quote,
    act: async (page) => {
      const size = page.viewportSize();
      if (size === null) throw new Error("This window has no size");
      await page.setViewportSize({ ...size, width: Math.round(size.width * 0.8) });
      await page.evaluate(TWO_FRAMES);
      await page.setViewportSize(size);
    },
    phone: true,
  },
  ...OTHERS,
];
