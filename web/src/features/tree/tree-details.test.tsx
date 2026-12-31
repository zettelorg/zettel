import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { Page } from "@/api/types";
import { testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { atTop } from "@/test/pages";
import { aWorkspace, signedIn } from "@/test/people";
import { holdClock, passes, settle } from "@/test/rest";

import { aNode } from "./testing";
import { aPage, mine, openTree, P, row, rowNames, showRows, W } from "./view-testing";

const page = (n: number) => testId("PageId", n);

// Engineering: Meeting agenda (1), Meeting notes (2), Recipes (3).
const pages = [
  aNode(1, { title: "Meeting agenda" }),
  aNode(2, { title: "Meeting notes" }),
  aNode(3, { title: "Recipes" }),
];

function held<Answer>() {
  let release: (answer: Answer) => void = () => undefined;
  const promise = new Promise<Answer>((resolve) => (release = resolve));
  return { promise, release };
}

describe("typing a name", () => {
  it("takes a space as part of the name, and opens nothing", async () => {
    const { user, router } = await openTree({ pages });
    holdClock();
    act(() => row("Engineering").focus());
    await user.keyboard("Meeting n");
    expect(row("Meeting notes")).toHaveFocus();
    expect(router.state.location.pathname).toBe("/w/family");
    // A space that starts nothing is the row's own key again. Longer than typed letters are kept in mind.
    await passes(700);
    await user.keyboard(" ");
    await waitFor(() => expect(router.state.location.pathname).not.toBe("/w/family"));
  });
});

describe("a page that is being made", () => {
  it("is made once by a double click on “New page”", async () => {
    const { user, api } = await openTree({
      pages,
      more: { [`POST ${P}`]: () => aPage(aNode(9, { title: "", ...atTop(mine.id) })) },
    });
    await user.dblClick(screen.getByRole("button", { name: "New page" }));
    await waitFor(() => expect(rowNames()).toContain("Untitled"));
    expect(api.calls(`POST ${P}`)).toHaveLength(1);
  });

  it("is made once by a double click on the button of a row", async () => {
    const { user, api } = await openTree({
      pages,
      more: { [`POST ${P}`]: () => aPage(aNode(9, { title: "" })) },
    });
    await user.hover(row("Recipes"));
    await user.dblClick(screen.getByRole("button", { name: "New page in Recipes" }));
    await waitFor(() => expect(api.calls(`POST ${P}`).length).toBeGreaterThan(0));
    await settle();
    expect(api.calls(`POST ${P}`)).toHaveLength(1);
  });

  it("shows once while its answer is awaited, also when the socket tells of it first", async () => {
    const reply = held<Page>();
    const made = aNode(9, { title: "", ...atTop(mine.id) });
    const { user, say, api, tree } = await openTree({
      pages,
      more: { [`POST ${P}`]: () => reply.promise, [`GET ${P}`]: () => listOf([made]) },
    });
    showRows(tree, 20);
    await user.click(screen.getByRole("button", { name: "New page" }));
    expect(rowNames().filter((name) => name === "Untitled")).toHaveLength(1);
    say({ type: "pages_changed", page_ids: [made.id] });
    await waitFor(() => expect(api.calls(`GET ${P}`)).toHaveLength(1));
    await settle();
    expect(rowNames().filter((name) => name === "Untitled")).toHaveLength(1);

    reply.release(aPage(made));
    await waitFor(() => expect(row("Untitled")).not.toHaveAttribute("aria-busy"));
    expect(rowNames().filter((name) => name === "Untitled")).toHaveLength(1);
  });

  it("cannot be renamed, and has no menu, before the server has made it", async () => {
    const reply = held<Page>();
    const { user, api } = await openTree({ pages, more: { [`POST ${P}`]: () => reply.promise } });
    await user.click(screen.getByRole("button", { name: "New page" }));
    const placeholder = row("Untitled");
    expect(placeholder).toHaveAttribute("aria-busy", "true");
    act(() => placeholder.focus());
    await user.keyboard("{F2}");
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    fireEvent.contextMenu(placeholder);
    await settle();
    expect(screen.queryByRole("menu")).not.toBeInTheDocument();
    expect(api.calls(`PATCH ${P}/{page_id}`)).toHaveLength(0);
  });
});

describe("a page that is taken away", () => {
  it("does not open its name field again when it comes back", async () => {
    const { user, say } = await openTree({
      pages,
      more: { [`GET ${P}`]: () => listOf([aNode(3, { title: "Recipes" })]) },
    });
    act(() => row("Recipes").focus());
    await user.keyboard("{F2}");
    act(() => say({ type: "pages_removed", page_ids: [page(3)] }));
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    say({ type: "pages_changed", page_ids: [page(3)] });
    expect(await screen.findByRole("treeitem", { name: "Recipes" })).toBeInTheDocument();
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
  });

  it("says so in its menu, when that was open", async () => {
    const { say } = await openTree({ pages });
    fireEvent.contextMenu(row("Recipes"));
    await screen.findByRole("menuitem", { name: "Copy link" });
    act(() => say({ type: "pages_removed", page_ids: [page(3)] }));
    expect(
      await screen.findByRole("menuitem", { name: "This page is no longer there" }),
    ).toHaveAttribute("aria-disabled", "true");
    expect(screen.queryByRole("menuitem", { name: "Copy link" })).not.toBeInTheDocument();
  });
});

describe("a workspace that gets another name", () => {
  it("keeps its connection and the tree it has", async () => {
    const { say, api } = await openTree({ pages });
    api.mock({
      "GET /api/session": () => signedIn({ workspaces: [aWorkspace({ name: "Household" })] }),
      [`GET ${W}`]: () => aWorkspace({ name: "Household" }),
    });
    say({ type: "workspace_changed" });
    expect(await screen.findByRole("button", { name: /^Household/ })).toBeInTheDocument();
    await settle();
    expect(api.calls(`GET ${W}/tree`)).toHaveLength(1);
    // The same socket still speaks.
    api.mock({ [`GET ${P}`]: () => listOf([aNode(3, { title: "Still listening" })]) });
    say({ type: "pages_changed", page_ids: [page(3)] });
    expect(await screen.findByRole("treeitem", { name: "Still listening" })).toBeInTheDocument();
  });
});
