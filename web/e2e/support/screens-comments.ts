import { onPage as underTitle, openPanel, panel, thread } from "./comments.ts";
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
      const side = await openPanel(page);
      await side.getByRole("tab", { name: "Resolved" }).click();
      return side.getByText("Reopen to answer");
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
    ...onPage,
    name: "one thread, by its link",
    address: ({ thread: address }) => address,
    open: (page) => Promise.resolve(thread(panel(page), /^Comment by Ana on: Tuesday/)),
  },
  {
    ...onPage,
    name: "writing a comment on some words",
    address: ({ thread: address }) => address,
    open: async (page) => {
      await page.getByText("We leave").dblclick({ position: { x: 12, y: 12 } });
      await page
        .getByRole("toolbar", { name: "Formatting" })
        .getByRole("button", { name: "Comment", exact: true })
        .click();
      return page.getByRole("textbox", { name: "Comment on the marked words" });
    },
  },
  { route: "/w/$slug/inbox" },
  { route: "/w/$slug/inbox", name: "for a guest, who was told nothing", who: "guest" },
  {
    route: PAGE,
    name: "comments of a page in the trash",
    address: ({ trashed }) => trashed,
    open: (page) => Promise.resolve(underTitle(page).getByText("Which plan was this?")),
  },
];
