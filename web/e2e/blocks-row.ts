import { expect, type Locator, type Page } from "@playwright/test";

import { addPicture, markBack } from "./blocks-page.ts";

/**
 * After everything a person does to a page, the caret is where they would go on typing, and a letter
 * never writes over anything but marked text. One row for every step of `STEPS`: the page as it is
 * typed, what is done, and the page after an "X" typed right after it. A step without a row does not
 * compile.
 */
export interface Row {
  page: readonly string[];
  late: Late;
  act: (page: Page) => Promise<void>;
  /** What the page shows afterwards, or a look at it where the kinds and texts do not say enough. */
  then: readonly string[] | ((page: Page) => Promise<void>);
}

/**
 * What a step does while the files of the editor that are fetched after its first one have not
 * come. Everything that answers a key, a paste or a drop is in the first one, so most steps are
 * done `"at once"`, as when all is there. A step that is asked of something fetched later is a
 * `Wait`. One that is done with a control of a picture or a file is `"drawn later"`: the block
 * stands at once, which is the row `files`, and its controls are drawn when they have come, so
 * there is nothing to press before. One that is done with the handle beside a block is `Beside`:
 * the handle answers only pointing, and is drawn when it has come.
 */
export type Late = "at once" | "drawn later" | Wait | Beside;

export interface Beside {
  /** Brings the pointer to where the handle stands once it is here. */
  reach: (page: Page) => Promise<void>;
  /** What of the handle the step presses or takes. */
  control: (page: Page) => Locator;
}

/** A button of the handle beside the first block, by its name. */
export const beside = (name: string): Beside => ({
  reach: async (page) => {
    // From somewhere else: a pointer that is there already does not move.
    await page.mouse.move(0, 0);
    await page.locator(".ProseMirror > *").first().hover();
  },
  control: (page) => page.getByRole("button", { name }),
});

export interface Wait {
  /** What somebody does before it has come. */
  begin: (page: Page) => Promise<void>;
  /** What shows meanwhile that it was heard: that it is loading, or the thing itself. */
  meanwhile: (page: Page) => Locator;
  /** How somebody who does not wait gives it up, where going elsewhere is not enough. */
  leave?: (page: Page) => Promise<void>;
  /** What has to be there once it has come. */
  arrived?: (page: Page) => Promise<void>;
}

export const picture = (page: Page) => page.locator('[data-block="image"]');

/** That something is loading, as its place says it. */
export const loading = (page: Page) => page.getByRole("status").filter({ hasText: "Loading…" });

/** The menu of the block with the caret, opened before its entries have come. */
export const blockMenu = (
  before: (page: Page) => Promise<unknown> = () => Promise.resolve(),
): Wait => ({
  begin: async (page) => {
    await before(page);
    await page.keyboard.press("ControlOrMeta+/");
  },
  // The menu hangs from the handle, which is fetched later too: its place says that it is loading.
  meanwhile: loading,
  leave: (page) => page.keyboard.press("Escape"),
});

/** Text that is marked before its bar has come. */
export const marked: Wait = { begin: (page) => markBack(page, 5), meanwhile: loading };

/** A line, a picture below it that has arrived, and the caret in the empty line below both. */
export async function withPicture(page: Page): Promise<void> {
  await page.keyboard.press("Enter");
  await expect((await addPicture(page)).getByRole("img")).toBeVisible();
}
