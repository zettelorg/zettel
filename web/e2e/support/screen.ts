import type { Locator, Page } from "@playwright/test";

/** What `a11y.ts` makes before it opens the screens, and what some of their addresses need. */
export interface Made {
  invite: string;
  reset: string;
  /** Pages, by what they are for. */
  page: string;
  trashed: string;
  restricted: string;
  /** A page next to `page`, which no public link shows. */
  loose: string;
  /** What somebody without an account opens: the public link of `page`, and a page below it. */
  shared: string;
  sharedBelow: string;
  /** The same link, at the address of a page that it does not show. */
  notShared: string;
  /** The link to a thread that is about some words of a page. */
  thread: string;
  /** A database with a table, a board and a calendar, which the guest can read. */
  database: string;
  /** A page with that database in its text. */
  withRows: string;
  /** The screen of a tag that is on `page`. */
  tag: string;
}

/** One thing that a person can have in front of them. */
export interface Screen {
  /** The route in `src/app/entrances.ts` or `src/app/routes.tsx`: `tooling/screens.test.ts` fails for one that is not here. */
  route: string;
  /** What is open on it, for a screen that is here more than once. */
  name?: string;
  /** Who looks at it, if not Ana. */
  who?: "nobody" | "guest" | "without a workspace";
  /** Its address, if that is more than the route with `family` in it. */
  address?: (made: Made) => string;
  /** Opens what is to be looked at and answers with it. Without one it is the heading of the screen. */
  open?: (page: Page) => Promise<Locator>;
  /** What `expectAccessible` looks at, if not everything. */
  part?: "[role=menu]";
}

export const press = (page: Page, name: string | RegExp) =>
  page.getByRole("button", { name }).click();

/** Presses a button and answers with the dialog that it opens. */
export const dialogOf = (button: string | RegExp) => async (page: Page) => {
  await press(page, button);
  return page.getByRole("dialog");
};

/** Chooses from the menu of the first row in a list, and answers with the dialog that it opens. */
export const rowDialog =
  (subject: string, item: string, role: "dialog" | "alertdialog") => async (page: Page) => {
    await press(page, `Actions for ${subject}`);
    await page.getByRole("menuitem", { name: item, exact: true }).click();
    return page.getByRole(role);
  };

/** Presses a button and answers with the question that it asks. */
export const alert = (button: string | RegExp) => async (page: Page) => {
  await press(page, button);
  return page.getByRole("alertdialog");
};
