import { act, screen } from "@testing-library/react";

import { setClientHeight } from "@/test/dom";
import { openApp, type Opening } from "@/test/workspace";

export { addressOf, aPage, engineering, mine, openApp, P, W, type Opening } from "@/test/workspace";

/** The same, and waits until the tree is drawn in the sidebar. */
export async function openTree(opening: Opening) {
  const app = await openApp(opening);
  return { ...app, tree: await screen.findByRole("tree", { name: "Pages" }) };
}

/** The row of a page or a space, by its name. */
export const row = (name: string) => screen.getByRole("treeitem", { name });
export const rowNames = () =>
  screen.getAllByRole("treeitem").map((item) => item.getAttribute("aria-label"));

/** Gives the list of rows a height, which jsdom has not: room for `rows` rows. */
export function showRows(tree: HTMLElement, rows: number): void {
  const scroller = tree.parentElement;
  if (scroller === null) throw new Error("the tree has no scroller");
  act(() => {
    setClientHeight(scroller, rows * 30);
  });
}
