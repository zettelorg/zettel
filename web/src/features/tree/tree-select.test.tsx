import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { apiFailure } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { testId } from "@/test/ids";
import { atTop, pageInTrash, pagesInTrash } from "@/test/pages";

import { drag } from "./drag-testing";
import { aChild, aNode } from "./testing";
import { addressOf, aPage, engineering, mine, openTree, P, row, W } from "./view-testing";

vi.mock("@atlaskit/pragmatic-drag-and-drop/element/adapter", async () => {
  const { fakeAdapter } = await import("./drag-testing");
  return fakeAdapter;
});

const page = (n: number) => testId("PageId", n);
const moves = `POST ${P}/{page_id}/move` as const;
const trash = `POST ${W}/trash` as const;

// Engineering: One, Two > Inner, Three, Locked (view only), Four.
const pages = [
  aNode(1, { title: "One" }),
  aNode(2, { title: "Two" }),
  aChild(5, 2, { title: "Inner" }),
  aNode(3, { title: "Three" }),
  aNode(4, { title: "Locked", level: "view" }),
  aNode(6, { title: "Four" }),
];

async function open() {
  const opened = await openTree({
    pages,
    spaces: [engineering, mine],
    more: {
      [moves]: ({ path }) =>
        aPage(pages.find(({ id }) => id === path.page_id) ?? aNode(1, { title: "One" })),
      [trash]: ({ body }) => pagesInTrash(body),
    },
  });
  const { user, api } = opened;
  const click = async (name: string, key?: "Control" | "Meta" | "Shift") => {
    if (key !== undefined) await user.keyboard(`{${key}>}`);
    await user.click(within(row(name)).getByRole("link", { hidden: true }));
    if (key !== undefined) await user.keyboard(`{/${key}}`);
  };
  const choose = async (name: string, item: string) => {
    fireEvent.contextMenu(row(name));
    await user.click(await screen.findByRole("menuitem", { name: item }));
  };
  const moved = () => api.calls(moves).map(({ path }) => path);
  return { ...opened, click, choose, moved };
}

const selected = () =>
  screen
    .queryAllByRole("treeitem", { selected: true })
    .map((item) => item.getAttribute("aria-label"));

describe("selecting pages in the sidebar", () => {
  it("takes pages in with Ctrl or Cmd and a click, opens none, and a plain click ends it", async () => {
    const { click, tree } = await open();
    expect(tree).toHaveAttribute("aria-multiselectable", "true");
    const before = window.location.pathname;
    await click("One", "Control");
    await click("Three", "Meta");
    expect(selected()).toEqual(["One", "Three"]);
    await click("One", "Control");
    expect(selected()).toEqual(["Three"]);
    expect(window.location.pathname).toBe(before);
    await click("Two");
    expect(selected()).toEqual([]);
  });

  it("takes in everything up to a click with Shift, from the last one that was picked", async () => {
    const { click } = await open();
    await click("Three", "Control");
    await click("One", "Shift");
    expect(selected()).toEqual(["One", "Two", "Three"]);
    // From the same start again.
    await click("Two", "Shift");
    expect(selected()).toEqual(["Two", "Three"]);
  });

  it("starts at the page on screen when nothing is selected yet", async () => {
    const { user } = await openTree({
      pages,
      spaces: [engineering],
      at: addressOf(aNode(1)),
    });
    await waitFor(() => expect(row("One")).toHaveAttribute("aria-current", "page"));
    await user.keyboard("{Shift>}");
    await user.click(within(row("Two")).getByRole("link", { hidden: true }));
    await user.keyboard("{/Shift}");
    expect(selected()).toEqual(["One", "Two"]);
  });

  it("goes with the keys: Shift and the arrows, Ctrl and the space bar, and Escape", async () => {
    const { user } = await open();
    act(() => row("One").focus());
    await user.keyboard("{Shift>}{ArrowDown}{ArrowDown}{/Shift}");
    expect(selected()).toEqual(["One", "Two", "Three"]);
    expect(document.activeElement).toBe(row("Three"));
    await user.keyboard("{Shift>}{ArrowUp}{/Shift}");
    expect(selected()).toEqual(["One", "Two"]);
    await user.keyboard("{Control>} {/Control}");
    expect(selected()).toEqual(["One"]);
    await user.keyboard("{Escape}");
    expect(selected()).toEqual([]);
  });

  it("goes on across a page that cannot be selected, one key at a time", async () => {
    const { user } = await open();
    act(() => row("Two").focus());
    await user.keyboard("{Shift>}{ArrowDown}{ArrowDown}{/Shift}");
    expect(document.activeElement).toBe(row("Locked"));
    await user.keyboard("{Shift>}{ArrowDown}{/Shift}");
    expect(selected()).toEqual(["Two", "Three", "Four"]);
  });

  it("leaves the text of a name that is typed to the browser, also with Shift", async () => {
    const { user } = await open();
    act(() => row("One").focus());
    await user.keyboard("{F2}");
    const field = await screen.findByRole("textbox", { name: "Title of the page" });
    // `false`: somebody kept the browser from doing what it does.
    expect(fireEvent.mouseDown(field, { shiftKey: true })).toBe(true);
    expect(fireEvent.mouseDown(row("Two"), { shiftKey: true })).toBe(false);
  });

  it("leaves a page that the person may not change out of it", async () => {
    const { click } = await open();
    await click("One", "Control");
    fireEvent.click(row("Locked"), { ctrlKey: true });
    expect(selected()).toEqual(["One"]);
    expect(row("Locked")).not.toHaveAttribute("aria-selected");
  });
});

describe("what is done with the selected pages", () => {
  it("puts all of them in the trash with one request, and selects nothing any more", async () => {
    const { click, choose, api } = await open();
    await click("One", "Control");
    await click("Three", "Control");
    await choose("One", "Move 2 pages to trash");
    await waitFor(() => expect(screen.queryByRole("treeitem", { name: "One" })).toBeNull());
    expect(screen.queryByRole("treeitem", { name: "Three" })).toBeNull();
    expect(row("Two")).toBeInTheDocument();
    expect(api.calls(trash).map(({ body }) => body)).toEqual([{ page_ids: [page(1), page(3)] }]);
    expect(selected()).toEqual([]);
  });

  it("keeps all of them when the server refuses, still selected", async () => {
    const { click, choose, api } = await open();
    api.mock({ [trash]: () => apiFailure("forbidden") });
    await click("One", "Control");
    await click("Three", "Control");
    await choose("Three", "Move 2 pages to trash");
    await waitFor(() => expect(api.calls(trash)).toHaveLength(1));
    await waitFor(() => expect(row("One")).not.toHaveAttribute("aria-busy"));
    expect(selected()).toEqual(["One", "Three"]);
  });

  it("keeps what was selected while the server was asked", async () => {
    const { click, choose, api } = await open();
    const answer = deferred();
    api.mock({
      [trash]: async ({ body }) => {
        await answer.promise;
        return pagesInTrash(body);
      },
    });
    await click("One", "Control");
    await click("Three", "Control");
    await choose("One", "Move 2 pages to trash");
    await waitFor(() => expect(api.calls(trash)).toHaveLength(1));
    await click("Two", "Control");
    answer.resolve();
    await waitFor(() => expect(screen.queryByRole("treeitem", { name: "One" })).toBeNull());
    expect(selected()).toEqual(["Two"]);
  });

  it("is about one page alone when its menu is opened and it is not selected", async () => {
    const { click, api, choose } = await open();
    await click("One", "Control");
    await click("Three", "Control");
    api.mock({ [`POST ${P}/{page_id}/trash`]: ({ path }) => pageInTrash(path.page_id) });
    await choose("Two", "Move to trash");
    expect(selected()).toEqual([]);
    await waitFor(() => expect(screen.queryByRole("treeitem", { name: "Two" })).toBeNull());
    expect(api.calls(trash)).toEqual([]);
  });

  it("drags all of them, in their order, and one that is not selected alone", async () => {
    const { click, moved, api } = await open();
    await click("One", "Control");
    await click("Two", "Control");
    const both = drag(row("Two"));
    expect(row("One").className).toContain("opacity-40");
    both?.over(row("Three"), { part: 0.9 });
    both?.drop();
    await waitFor(() =>
      expect(moved()).toMatchObject([{ page_id: page(2) }, { page_id: page(1) }]),
    );
    expect(api.calls(moves)[0]?.body).toMatchObject({ after_page_id: page(3) });

    const alone = drag(row("Three"));
    expect(selected()).toEqual([]);
    alone?.cancel();
  });

  it("asks once about pages that other people could open then, and moves all with one yes", async () => {
    const { click, choose, user, api } = await open();
    api.mock({
      [moves]: ({ path, body }) =>
        body.access_change === "accept"
          ? aPage(aNode(path.page_id === page(1) ? 1 : 3, atTop(mine.id)))
          : apiFailure("access_would_change"),
    });
    await click("One", "Control");
    await click("Three", "Control");
    await choose("One", "Move 2 pages to…");
    const dialog = await screen.findByRole("dialog", { name: "Move 2 pages to" });
    await user.click(within(dialog).getByRole("treeitem", { name: "Private" }));
    const question = await screen.findByRole("alertdialog", {
      name: "Move 2 pages to your private space?",
    });
    expect(api.calls(moves)).toHaveLength(2);
    await user.click(within(question).getByRole("button", { name: "Move" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(api.calls(moves).slice(2)).toMatchObject([
      { path: { page_id: page(1) }, body: { access_change: "accept" } },
      { path: { page_id: page(3) }, body: { access_change: "accept" } },
    ]);
  });
});
