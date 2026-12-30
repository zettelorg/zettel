import { onPage as underTitle, openPanel, thread } from "./comments.ts";
import type { Made, Screen } from "./screen.ts";

const PAGE = "/w/$slug/p/$pageRef";

const onPage = { route: PAGE, address: (made: Made) => made.page };

/**
 * The comments of a page. Every screen is looked at on a desktop, where all comments of the page
 * are in a panel beside it, and on a phone, where they are in a sheet under it.
 */
export const commentScreens: readonly Screen[] = [
  {
    ...onPage,
    name: "all comments",
    open: async (page) => thread(await openPanel(page), /^Comment by Ana on the page, 1 answer/),
  },
  {
    ...onPage,
    name: "resolved comments",
    open: async (page) => {
      const panel = await openPanel(page);
      await panel.getByRole("tab", { name: "Resolved" }).click();
      return panel.getByText("Reopen to answer");
    },
  },
  {
    ...onPage,
    name: "writing a comment",
    open: async (page) => {
      await underTitle(page).getByRole("button", { name: "Add a comment…" }).click();
      return page.getByRole("textbox", { name: "Add a comment" });
    },
  },
  {
    ...onPage,
    name: "a thread with all that was said in it",
    open: async (page) => {
      const asked = thread(underTitle(page), /^Comment by Ana on the page, 1 answer/);
      await asked.getByRole("button", { name: "Answer…" }).click();
      return asked.getByRole("textbox", { name: "Answer" });
    },
  },
  {
    route: PAGE,
    name: "comments of a page in the trash",
    address: ({ trashed }) => trashed,
    open: (page) => Promise.resolve(underTitle(page).getByText("Which plan was this?")),
  },
];
