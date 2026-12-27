import { alert, dialogOf, type Made, press, type Screen } from "./screen.ts";

const PAGE = "/w/$slug/p/$pageRef";
const TAG = "/w/$slug/tags/$tagId";

const onPage = { route: PAGE, address: (made: Made) => made.page };
const onTag = { route: TAG, address: (made: Made) => made.tag };

/** No tag has this id. */
const NO_TAG = "/w/family/tags/00000000-0000-7000-8000-000000000000";

/** The row of tags on a page, while one is chosen. */
export const tagsOnPage: readonly Screen[] = [
  {
    ...onPage,
    name: "choosing a tag",
    open: async (page) => {
      await page.getByRole("combobox", { name: "Add a tag" }).click();
      return page.getByRole("option", { name: "Later", exact: true });
    },
  },
  {
    ...onPage,
    name: "a tag that would be made",
    open: async (page) => {
      await page.getByRole("combobox", { name: "Add a tag" }).fill("Brand new");
      return page.getByRole("option", { name: /New tag/ });
    },
  },
];

/** The screen of one tag. */
export const tagScreens: readonly Screen[] = [
  onTag,
  { ...onTag, name: "as a guest", who: "guest" },
  { ...onTag, name: "renaming", open: dialogOf("Rename") },
  {
    ...onTag,
    name: "its colour",
    open: async (page) => {
      await press(page, "Colour");
      return page.getByRole("radio", { name: "Rose" });
    },
  },
  { ...onTag, name: "deleting", open: alert("Delete…") },
  { route: TAG, name: "not found", address: () => NO_TAG },
];
