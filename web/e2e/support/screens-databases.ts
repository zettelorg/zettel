import { type Made, type Screen } from "./screen.ts";

const onDatabase = {
  route: "/w/$slug/p/$pageRef",
  address: (made: Made) => made.database,
};

const view = (name: string) => ({
  ...onDatabase,
  name: `a database as a ${name.toLowerCase()}`,
  open: async (page: Parameters<NonNullable<Screen["open"]>>[0]) => {
    await page.getByRole("tab", { name, exact: true }).click();
    return page.getByRole("tabpanel").getByText("Order seeds").first();
  },
});

/** A database, its layouts, and what opens on it. */
export const databaseScreens: readonly Screen[] = [
  view("Table"),
  view("Board"),
  view("Calendar"),
  { ...view("Table"), name: "a database, for a guest who reads", who: "guest" },
  {
    ...onDatabase,
    name: "the options of a cell",
    open: async (page) => {
      await page.getByRole("gridcell", { name: "To do", exact: true }).first().click();
      return page.getByRole("option", { name: "Doing", exact: true });
    },
  },
  {
    ...onDatabase,
    name: "the date of a cell",
    open: async (page) => {
      const row = page.getByRole("row").filter({ hasText: "Order seeds" });
      await row.getByRole("gridcell").nth(2).click();
      return page.getByRole("checkbox", { name: "Several days" });
    },
  },
  {
    ...onDatabase,
    name: "the menu of a column",
    part: "[role=menu]",
    open: async (page) => {
      await page.getByRole("columnheader", { name: "Status" }).getByRole("button").click();
      return page.getByRole("menu");
    },
  },
  {
    ...onDatabase,
    name: "the menu of a row",
    part: "[role=menu]",
    open: async (page) => {
      const row = page.getByRole("row").filter({ hasText: "Order seeds" });
      await row.hover();
      await row.getByRole("button", { name: "Actions for Order seeds" }).click();
      return page.getByRole("menu");
    },
  },
  {
    ...onDatabase,
    name: "the menu of a view",
    part: "[role=menu]",
    open: async (page) => {
      await page.getByRole("button", { name: "View", exact: true }).click();
      return page.getByRole("menu");
    },
  },
  {
    ...onDatabase,
    name: "one more column",
    open: async (page) => {
      const add = page.getByRole("button", { name: "Add a column" });
      await add.scrollIntoViewIfNeeded();
      await add.click();
      return page.getByRole("option", { name: /^Relation/ });
    },
  },
  {
    ...onDatabase,
    name: "a filter",
    open: async (page) => {
      await page.getByRole("button", { name: "Filter" }).click();
      await page.getByRole("button", { name: "Add a filter" }).click();
      await page.getByRole("menuitem", { name: "Status" }).click();
      return page.getByRole("button", { name: /^Compare Status with/ });
    },
  },
  {
    ...onDatabase,
    name: "the options of a column",
    open: async (page) => {
      await page.getByRole("columnheader", { name: "Status" }).getByRole("button").click();
      await page.getByRole("menuitem", { name: "Edit options…" }).click();
      return page.getByRole("dialog").getByRole("textbox", { name: "Name of a new option" });
    },
  },
  {
    ...onDatabase,
    name: "a row, beside its database or as a page",
    open: async (page) => {
      const row = page.getByRole("row").filter({ hasText: "Order seeds" });
      await row.getByRole("gridcell").first().click();
      // Where there is room a press writes in the name, and a key opens the row.
      if (await page.getByRole("textbox", { name: "Name of Order seeds" }).isVisible()) {
        await page.keyboard.press("Escape");
        await page.keyboard.press("Control+Enter");
      }
      return page
        .getByRole("region", { name: /^Properties/ })
        .getByText("Status")
        .last();
    },
  },
  {
    route: "/w/$slug/p/$pageRef",
    address: ({ withRows }) => withRows,
    name: "a database in the text of a page",
    open: (page) => {
      const text = page.getByRole("textbox", { name: "Page text" });
      return Promise.resolve(text.getByRole("gridcell", { name: "Order seeds" }));
    },
  },
  {
    route: "/w/$slug/p/$pageRef",
    address: ({ withRows }) => withRows,
    name: "choosing a database for a text",
    open: async (page) => {
      await page.getByText("What is to do:").click();
      await page.keyboard.press("End");
      await page.keyboard.press("Enter");
      await page.keyboard.type("/existing");
      await page.keyboard.press("Enter");
      return page.getByRole("dialog").getByRole("button", { name: /^Garden/ });
    },
  },
  {
    route: "/w/$slug/p/$pageRef",
    address: ({ page }) => page,
    name: "adding a property",
    open: async (page) => {
      await page.getByRole("button", { name: "Add a property" }).click();
      return page.getByRole("option", { name: /^Text/ });
    },
  },
];
