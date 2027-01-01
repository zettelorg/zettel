import { expect, type Locator, type Page, test } from "@playwright/test";

import {
  arrive,
  block,
  goTo,
  kindOf,
  longPage,
  movesDuring,
  press,
  read,
  text,
} from "./view-stays-page.ts";

/**
 * **The view moves only when somebody asked for that.** Each engine gives the focus and keeps its caret in its own way,
 * so these run in each: `view-stays.spec.ts`, `…-firefox` and `…-webkit`.
 *
 * A new thing that can be pressed, closed or left is one line in one of the lists.
 */

interface Press {
  on: string;
  at: (page: Page) => Locator;
  /** What the pointer has to be on first: some buttons are there only then. */
  over?: (page: Page) => Locator;
  /** What is so once the press has done what it does. */
  then: (page: Page) => Promise<void>;
}

/** The block that is selected is this one. */
const selects = (kind: string) => async (page: Page) =>
  expect(block(page, kind).first()).toHaveClass(/ProseMirror-selectednode/);
const picture = (page: Page) => block(page, "image").locator("img");
/** It is shown, and pressing it changes nothing that is seen. */
const onlyThat = () => Promise.resolve();
const hasFocus = async (page: Page) => expect(text(page)).toBeFocused();

/** Everything on a page that can be pressed without being text, and some that is. */
export const PRESSES: Press[] = [
  { on: "a picture", at: picture, then: selects("image") },
  { on: "a file", at: (page) => block(page, "file"), then: selects("file") },
  { on: "a divider", at: (page) => block(page, "divider"), then: selects("divider") },
  {
    on: "the code",
    at: (page) => block(page, "codeBlock").first().locator("code"),
    then: hasFocus,
  },
  { on: "a cell", at: (page) => block(page, "table").getByText("Milk"), then: hasFocus },
  {
    on: "the box of a task",
    at: (page) => kindOf(page, "todo").getByRole("checkbox"),
    then: async (page) => expect(kindOf(page, "todo").getByRole("checkbox")).toBeChecked(),
  },
  {
    on: "how a picture is aligned",
    over: picture,
    at: (page) => block(page, "image").getByRole("button", { name: "Centre" }),
    then: async (page) =>
      expect(block(page, "image").getByRole("button", { name: "Centre" })).toHaveAttribute(
        "aria-pressed",
        "true",
      ),
  },
  {
    on: "the width of a picture",
    over: picture,
    at: (page) => block(page, "image").getByRole("slider"),
    then: hasFocus,
  },
  {
    on: "the language of code",
    at: (page) => block(page, "codeBlock").first().getByRole("combobox"),
    then: async (page) => expect(page.getByRole("listbox")).toBeVisible(),
  },
  { on: "a diagram", at: (page) => block(page, "codeBlock").nth(1).locator("img"), then: onlyThat },
  {
    on: "the head of a diagram",
    at: (page) => block(page, "codeBlock").nth(1).getByText("Diagram"),
    then: onlyThat,
  },
  {
    on: "the head of a page of HTML",
    at: (page) => block(page, "codeBlock").nth(2).getByText("HTML", { exact: true }),
    then: onlyThat,
  },
  { on: "a quote", at: (page) => kindOf(page, "quote"), then: hasFocus },
];

export function viewStays(): void {
  test.describe.configure({ mode: "serial" });
  let address = "";

  test("the first press on a page that was only read", async ({ page }) => {
    test.setTimeout(PRESSES.length * 15_000);
    await arrive(page);
    address = await longPage(page);
    const moved: Record<string, unknown> = {};
    for (const { on, over, at, then } of PRESSES) {
      moved[on] = await test.step(on, async () => {
        await read(page, address);
        await goTo((over ?? at)(page));
        if (over) await over(page).hover();
        return movesDuring(page, async () => {
          await press(at(page));
          await then(page);
        });
      });
    }
    expect(moved).toEqual(Object.fromEntries(PRESSES.map(({ on }) => [on, []])));
  });
}
