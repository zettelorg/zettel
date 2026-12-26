import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { Page } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { aWorkspace } from "@/test/people";

import { aChild, aDetached, aNode, aPart, manyNodes } from "./testing";
import {
  addressOf,
  aPage,
  engineering,
  mine,
  openTree,
  P,
  row,
  rowNames,
  showRows,
  W,
} from "./view-testing";

const page = (n: number) => testId("PageId", n);
const inPrivate = { space_id: mine.id };

// Engineering: Plan (1) > Budget (2) > Flights (3); Notes (4). Private: Diary (5).
const family = [
  aNode(1, { title: "Plan" }),
  aChild(2, 1, { title: "Budget" }),
  aChild(3, 2, { title: "Flights" }),
  aNode(4, { title: "Notes" }),
  aNode(5, { title: "Diary", ...inPrivate }),
];

function held<Answer>() {
  let release: (answer: Answer) => void = () => undefined;
  const promise = new Promise<Answer>((resolve) => (release = resolve));
  return { promise, release };
}

describe("the tree in the sidebar", () => {
  it("is a tree: every row says its level, its place and whether it is open", async () => {
    await openTree({ pages: family });
    expect(rowNames()).toEqual(["Engineering", "Plan", "Notes", "Private", "Diary"]);
    expect(row("Engineering")).toHaveAttribute("aria-expanded", "true");
    expect(row("Engineering")).toHaveAttribute("aria-level", "1");
    expect(row("Engineering")).toHaveAttribute("aria-setsize", "2");
    expect(row("Plan")).toHaveAttribute("aria-expanded", "false");
    expect(row("Plan")).toHaveAttribute("aria-level", "2");
    expect(row("Notes")).toHaveAttribute("aria-posinset", "2");
    expect(row("Notes")).toHaveAttribute("aria-setsize", "2");
    expect(row("Notes")).not.toHaveAttribute("aria-expanded");
    expect(within(row("Plan")).getByRole("link")).toHaveAttribute(
      "href",
      addressOf(family[0] ?? aNode(1)),
    );
  });

  it("has one row that Tab stops on", async () => {
    const { user } = await openTree({ pages: family });
    const stops = () => screen.getAllByRole("treeitem").filter((item) => item.tabIndex === 0);
    expect(stops()).toEqual([row("Engineering")]);
    await user.click(row("Notes"));
    expect(stops()).toEqual([row("Notes")]);
  });

  it("moves with the arrow keys, Home and End, and opens and closes rows", async () => {
    const { user } = await openTree({ pages: family });
    act(() => row("Engineering").focus());
    await user.keyboard("{ArrowDown}");
    expect(row("Plan")).toHaveFocus();
    await user.keyboard("{ArrowRight}");
    expect(row("Plan")).toHaveAttribute("aria-expanded", "true");
    await user.keyboard("{ArrowRight}");
    expect(row("Budget")).toHaveFocus();
    expect(row("Budget")).toHaveAttribute("aria-level", "3");
    await user.keyboard("{ArrowLeft}");
    expect(row("Plan")).toHaveFocus();
    await user.keyboard("{ArrowLeft}");
    expect(row("Plan")).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByRole("treeitem", { name: "Budget" })).not.toBeInTheDocument();
    await user.keyboard("{End}");
    expect(row("Diary")).toHaveFocus();
    await user.keyboard("{Home}");
    expect(row("Engineering")).toHaveFocus();
  });

  it("finds a row by the letters that are typed", async () => {
    const { user } = await openTree({ pages: family });
    act(() => row("Engineering").focus());
    await user.keyboard("n");
    expect(row("Notes")).toHaveFocus();
    await user.keyboard("o");
    expect(row("Notes")).toHaveFocus();
  });

  it("opens the page on Enter, and on a click", async () => {
    const { user, router } = await openTree({ pages: family });
    act(() => row("Notes").focus());
    await user.keyboard("{Enter}");
    await waitFor(() =>
      expect(router.state.location.pathname).toBe(addressOf(family[3] ?? aNode(4))),
    );
    expect(row("Notes")).toHaveAttribute("aria-current", "page");
    await user.click(within(row("Diary")).getByRole("link"));
    await waitFor(() => expect(row("Diary")).toHaveAttribute("aria-current", "page"));
    expect(row("Notes")).not.toHaveAttribute("aria-current");
  });

  it("opens what the page on screen is in, and marks its row", async () => {
    await openTree({ pages: family, at: addressOf(family[2] ?? aNode(3)) });
    expect(await screen.findByRole("treeitem", { name: "Flights" })).toHaveAttribute(
      "aria-current",
      "page",
    );
    expect(row("Plan")).toHaveAttribute("aria-expanded", "true");
    expect(row("Budget")).toHaveAttribute("aria-expanded", "true");
  });

  it("keeps a closed space closed when the app is opened again", async () => {
    const first = await openTree({ pages: family });
    await first.user.click(row("Engineering"));
    expect(rowNames()).toEqual(["Engineering", "Private", "Diary"]);
    first.unmount();
    await openTree({ pages: family });
    expect(rowNames()).toEqual(["Engineering", "Private", "Diary"]);
  });

  it("lists what was shared by title, under a heading of its own", async () => {
    await openTree({
      pages: [aDetached(1, { title: "pears" }), aDetached(2, { title: "Apples" })],
      spaces: [],
      me: { workspaces: [aWorkspace({ role: "guest" })] },
    });
    expect(rowNames()).toEqual(["Shared with me", "Apples", "pears"]);
    expect(screen.queryByRole("button", { name: "New page" })).not.toBeInTheDocument();
  });
});

describe("a long tree", () => {
  const many = manyNodes(10_000, 10_000);

  it("has at most 60 rows in the document, also at its end", async () => {
    const { user, tree } = await openTree({ pages: many });
    showRows(tree, 30);
    const drawn = () => screen.getAllByRole("treeitem");
    expect(drawn().length).toBeLessThanOrEqual(60);
    expect(drawn().length).toBeGreaterThanOrEqual(30);

    act(() => row("Engineering").focus());
    await user.keyboard("{End}");
    expect(row("Private")).toHaveFocus();
    expect(drawn().length).toBeLessThanOrEqual(60);
    expect(row("Page 10000")).toBeInTheDocument();

    await user.keyboard("{Home}");
    expect(row("Engineering")).toHaveFocus();
    expect(drawn().length).toBeLessThanOrEqual(60);
    expect(tree.style.height).toBe(`${(10_000 + 3) * 30}px`);
  });

  it("keeps the row with focus in the document when it is scrolled away", async () => {
    const { tree } = await openTree({ pages: many });
    showRows(tree, 30);
    act(() => row("Page 3").focus());
    const scroller = tree.parentElement;
    act(() => scroller?.scrollTo({ top: 5000 * 30 }));
    expect(row("Page 3")).toHaveFocus();
    expect(screen.getAllByRole("treeitem").length).toBeLessThanOrEqual(60);
    expect(screen.queryByRole("treeitem", { name: "Page 4" })).not.toBeInTheDocument();
  });

  it("draws more than 60 rows only in a window that shows more", async () => {
    const { tree } = await openTree({ pages: many });
    showRows(tree, 80);
    expect(screen.getAllByRole("treeitem").length).toBeGreaterThanOrEqual(80);
    expect(screen.getAllByRole("treeitem").length).toBeLessThanOrEqual(82);
  });
});

describe("changing pages from the tree", () => {
  it("renames with F2: Enter keeps the title, and the server is told", async () => {
    const reply = held<Page>();
    const { user, api } = await openTree({
      pages: family,
      more: { [`PATCH ${P}/{page_id}`]: () => reply.promise },
    });
    act(() => row("Notes").focus());
    await user.keyboard("{F2}");
    const field = screen.getByRole("textbox", { name: "Title of the page" });
    expect(field).toHaveFocus();
    expect(field).toHaveValue("Notes");
    await user.clear(field);
    await user.type(field, "Minutes{Enter}");

    expect(row("Minutes")).toHaveFocus();
    expect(api.calls(`PATCH ${P}/{page_id}`)[0]).toMatchObject({
      path: { page_id: page(4) },
      body: { edit: "set_title", title: "Minutes" },
    });
    reply.release(aPage(aNode(4, { title: "Minutes" })));
    await waitFor(() => expect(row("Minutes")).toBeInTheDocument());
  });

  it("shows the old title again when the server refuses the new one", async () => {
    const { user } = await openTree({
      pages: family,
      more: { [`PATCH ${P}/{page_id}`]: () => apiFailure("forbidden") },
    });
    act(() => row("Notes").focus());
    await user.keyboard("{F2}");
    await user.type(screen.getByRole("textbox"), " of May{Enter}");
    expect(await screen.findByRole("treeitem", { name: "Notes" })).toBeInTheDocument();
    expect(
      await screen.findByRole("heading", { name: "Mocked forbidden", hidden: true }),
    ).toBeInTheDocument();
  });

  it("gives a rename up on Escape, and keeps Enter for an input method that is composing", async () => {
    const { user, api } = await openTree({ pages: family });
    act(() => row("Notes").focus());
    await user.keyboard("{F2}");
    const field = screen.getByRole("textbox");
    await user.type(field, "x");
    fireEvent.keyDown(field, { key: "Enter", isComposing: true });
    expect(field).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    expect(row("Notes")).toHaveFocus();
    expect(api.calls(`PATCH ${P}/{page_id}`)).toHaveLength(0);
  });

  it("makes a page in the private space from “New page”, and opens it", async () => {
    const made = aNode(9, { title: "", ...inPrivate });
    const { user, api, router } = await openTree({
      pages: family,
      more: { [`POST ${P}`]: () => aPage(made) },
    });
    await user.click(screen.getByRole("button", { name: "New page" }));
    await waitFor(() => expect(router.state.location.pathname).toBe(addressOf(made)));
    expect(api.calls(`POST ${P}`)[0]?.body).toEqual({
      parent: { in: "space", space_id: mine.id },
      order: { to: "last" },
      title: "",
      icon: null,
    });
    expect(await screen.findByRole("treeitem", { name: "Untitled" })).toHaveAttribute(
      "aria-current",
      "page",
    );
  });

  it("has a menu on every page: by the right mouse button, and by the button on the row", async () => {
    const reply = held<null>();
    const { user, api } = await openTree({
      pages: family,
      more: { [`POST ${P}/{page_id}/trash`]: () => reply.promise },
    });
    fireEvent.contextMenu(row("Notes"));
    expect(await screen.findByRole("menuitem", { name: /Rename/ })).toBeInTheDocument();
    await user.keyboard("{Escape}");

    await user.click(within(row("Notes")).getByRole("button", { name: "More for Notes" }));
    await user.click(await screen.findByRole("menuitem", { name: "Move to trash" }));
    await waitFor(() => expect(api.calls(`POST ${P}/{page_id}/trash`)).toHaveLength(1));
    // Still there, and marked, until the server has moved it.
    expect(row("Notes")).toHaveAttribute("aria-busy", "true");
    reply.release(null);
    await waitFor(() =>
      expect(screen.queryByRole("treeitem", { name: "Notes" })).not.toBeInTheDocument(),
    );
  });

  it("makes a page inside another from the row's button, and shows it there", async () => {
    const made = aChild(9, 4, { title: "" });
    const { user, api } = await openTree({
      pages: family,
      more: { [`POST ${P}`]: () => aPage(made) },
    });
    await user.hover(row("Notes"));
    await user.click(within(row("Notes")).getByRole("button", { name: "New page in Notes" }));
    await waitFor(() => expect(api.calls(`POST ${P}`)).toHaveLength(1));
    expect(api.calls(`POST ${P}`)[0]?.body).toMatchObject({
      parent: { in: "page", page_id: page(4) },
    });
    expect(await screen.findByRole("treeitem", { name: "Untitled" })).toHaveAttribute(
      "aria-level",
      "3",
    );
    expect(row("Notes")).toHaveAttribute("aria-expanded", "true");
  });

  it("moves a page among its siblings with Alt and the arrows, as dragging would", async () => {
    const reply = held<Page>();
    const { user, api } = await openTree({
      pages: family,
      more: { [`POST ${P}/{page_id}/move`]: () => reply.promise },
    });
    act(() => row("Plan").focus());
    await user.keyboard("{Alt>}{ArrowDown}{/Alt}");
    expect(rowNames()).toEqual(["Engineering", "Notes", "Plan", "Private", "Diary"]);
    expect(row("Plan")).toHaveFocus();
    expect(row("Plan")).toHaveAttribute("aria-busy", "true");
    expect(api.calls(`POST ${P}/{page_id}/move`)[0]).toMatchObject({
      path: { page_id: page(1) },
      body: {
        parent: { in: "space", space_id: engineering.id },
        order: { to: "after", page_id: page(4) },
        access_change: "ask",
      },
    });
  });

  it("puts a page into any other from “Move to…”, without a pointer", async () => {
    const { user, api } = await openTree({
      pages: family,
      more: { [`POST ${P}/{page_id}/move`]: () => aPage(aChild(4, 5, inPrivate)) },
    });
    fireEvent.contextMenu(row("Notes"));
    await user.click(await screen.findByRole("menuitem", { name: "Move to…" }));
    const dialog = await screen.findByRole("dialog", { name: "Move “Notes” to" });
    const places = within(dialog).getByRole("tree", { name: "Where to" });
    // The page itself is no place for it.
    expect(within(places).queryByRole("treeitem", { name: "Notes" })).not.toBeInTheDocument();
    act(() => within(places).getByRole("treeitem", { name: "Diary" }).focus());
    await user.keyboard("{Enter}");

    await waitFor(() => expect(api.calls(`POST ${P}/{page_id}/move`)).toHaveLength(1));
    expect(api.calls(`POST ${P}/{page_id}/move`)[0]?.body).toEqual({
      parent: { in: "page", page_id: page(5) },
      order: { to: "last" },
      access_change: "ask",
    });
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("asks before a move that changes who can open the page, and names where it goes", async () => {
    const { user, api } = await openTree({
      pages: family,
      more: { [`POST ${P}/{page_id}/move`]: () => apiFailure("access_would_change") },
    });
    fireEvent.contextMenu(row("Diary"));
    await user.click(await screen.findByRole("menuitem", { name: "Move to…" }));
    const places = await screen.findByRole("tree", { name: "Where to" });
    await user.click(within(places).getByRole("treeitem", { name: "Engineering" }));

    const question = await screen.findByRole("alertdialog", {
      name: "Move “Diary” to Engineering?",
    });
    expect(question).toHaveTextContent(
      "Everyone who can open Engineering will be able to open this page.",
    );
    // Refused: the page is where it was.
    const diary = screen.getByRole("treeitem", { name: "Diary", hidden: true });
    expect(diary).toHaveAttribute("aria-level", "2");
    expect(diary).not.toHaveAttribute("aria-busy");

    api.mock({ [`POST ${P}/{page_id}/move`]: () => aPage(aNode(5, { title: "Diary" })) });
    await user.click(within(question).getByRole("button", { name: "Move" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(api.calls(`POST ${P}/{page_id}/move`).map(({ body }) => body)).toMatchObject([
      { access_change: "ask" },
      { parent: { in: "space", space_id: engineering.id }, access_change: "accept" },
    ]);
    expect(rowNames()).toEqual(["Engineering", "Plan", "Notes", "Diary", "Private"]);
  });
});

describe("what others change", () => {
  it("shows a new title, a new page and a removed one without a reload", async () => {
    const { say } = await openTree({
      pages: family,
      more: {
        [`GET ${P}`]: () => [aNode(4, { title: "Minutes" }), aNode(6, { title: "Recipes" })],
      },
    });
    say({ type: "pages_changed", page_ids: [page(4), page(6)] });
    expect(await screen.findByRole("treeitem", { name: "Minutes" })).toBeInTheDocument();
    expect(rowNames()).toEqual(["Engineering", "Plan", "Minutes", "Recipes", "Private", "Diary"]);

    act(() => say({ type: "pages_removed", page_ids: [page(1)] }));
    expect(rowNames()).toEqual(["Engineering", "Minutes", "Recipes", "Private", "Diary"]);
  });

  it("keeps focus in the tree when the page that had it is removed", async () => {
    const { say } = await openTree({ pages: family });
    act(() => row("Notes").focus());
    act(() => say({ type: "pages_removed", page_ids: [page(4)] }));
    expect(screen.getAllByRole("treeitem")).toContain(document.activeElement);
  });
});

describe("before there is a tree", () => {
  it("says that the pages are loading until the socket is ready and the tree is read", async () => {
    const answer = held<ReturnType<typeof aPart>>();
    const opened = openTree({ pages: [], more: { [`GET ${W}/tree`]: () => answer.promise } });
    expect(await screen.findByRole("status", { name: "Loading pages" })).toBeInTheDocument();
    answer.release(aPart(family));
    await opened;
    expect(screen.queryByRole("status", { name: "Loading pages" })).not.toBeInTheDocument();
  });

  it("says so when the pages cannot be loaded, and tries again when asked", async () => {
    let fails = true;
    const opened = openTree({
      pages: [],
      more: {
        [`GET ${W}/tree`]: () => {
          if (fails) throw new Error("no network");
          return aPart(family);
        },
      },
    });
    const retry = await screen.findByRole("button", { name: "Try now" });
    expect(screen.getByText(/could not be loaded/)).toBeInTheDocument();
    fails = false;
    fireEvent.click(retry);
    await opened;
    expect(rowNames()).toContain("Plan");
  });

  it("says how to start when there are no pages yet", async () => {
    await openTree({ pages: [] });
    expect(screen.getByText(/No pages yet/)).toBeInTheDocument();
    expect(rowNames()).toEqual(["Engineering", "Private"]);
  });
});
