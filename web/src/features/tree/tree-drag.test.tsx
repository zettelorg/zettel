import { act, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { testId } from "@/test/ids";

import { drag } from "./drag-testing";
import { aChild, aNode } from "./testing";
import { aPage, engineering, openTree, P, row, rowNames } from "./view-testing";

vi.mock("@atlaskit/pragmatic-drag-and-drop/element/adapter", async () => {
  const { fakeAdapter } = await import("./drag-testing");
  return fakeAdapter;
});

const page = (n: number) => testId("PageId", n);
const general = { in: "space", space_id: engineering.id };
const moves = `POST ${P}/{page_id}/move`;

// Engineering: One (1), Two (2) > Inner (5), Three (3), Locked (4, view only).
const pages = [
  aNode(1, { title: "One" }),
  aNode(2, { title: "Two" }),
  aChild(5, 2, { title: "Inner" }),
  aNode(3, { title: "Three" }),
  aNode(4, { title: "Locked", level: "view" }),
];

async function open() {
  const opened = await openTree({
    pages,
    spaces: [engineering],
    more: { [moves]: () => aPage(aNode(1, { title: "One" })) },
  });
  const held = (name: string) => {
    const going = drag(row(name));
    if (going === null) throw new Error(`${name} cannot be dragged`);
    return going;
  };
  const sent = () => opened.api.calls(moves).map(({ path, body }) => ({ path, body }));
  return { ...opened, held, sent };
}

describe("dragging a page", () => {
  it.each([
    {
      name: "onto a page: into it",
      part: 0.5,
      order: { to: "last" },
      parent: { in: "page", page_id: page(3) },
    },
    {
      name: "onto its upper edge: before it",
      part: 0.1,
      order: { to: "before", page_id: page(3) },
      parent: general,
    },
    {
      name: "onto its lower edge: after it",
      part: 0.9,
      order: { to: "after", page_id: page(3) },
      parent: general,
    },
  ])("$name", async ({ part, order, parent }) => {
    const { held, sent } = await open();
    const one = held("One");
    one.over(row("Three"), { part });
    one.drop();
    await waitFor(() => expect(sent()).toHaveLength(1));
    expect(sent()[0]).toMatchObject({
      path: { page_id: page(1) },
      body: { parent, order, access_change: "ask" },
    });
  });

  it("marks the row a page would go into, and draws a line where it would go between two", async () => {
    const { held, tree } = await open();
    const one = held("One");
    expect(row("One").className).toContain("opacity-40");
    one.over(row("Three"), { part: 0.5 });
    expect(row("Three")).toHaveAttribute("data-drop");
    expect(tree.querySelector("[data-drop-line]")).toBeNull();

    one.over(row("Three"), { part: 0.1 });
    expect(row("Three")).not.toHaveAttribute("data-drop");
    // Above the fifth row of the list: the heading, the space, One, Two, then Three.
    expect(tree.querySelector("[data-drop-line]")).toHaveStyle({ top: `${4 * 30 - 1}px` });
    one.cancel();
    expect(tree.querySelector("[data-drop-line]")).toBeNull();
    expect(row("One").className).not.toContain("opacity-40");
  });

  it("goes further out the nearer to the edge it is dropped below the last page of a page", async () => {
    const { held, sent, user } = await open();
    act(() => row("Two").focus());
    await user.keyboard("{ArrowRight}");
    // At the depth of Inner it stays in Two, after Inner.
    const inside = held("One");
    inside.over(row("Inner"), { part: 0.9, x: 6 + 2 * 16 });
    inside.drop();
    await waitFor(() => expect(sent()).toHaveLength(1));
    expect(sent()[0]?.body).toMatchObject({
      parent: { in: "page", page_id: page(2) },
      order: { to: "after", page_id: page(5) },
    });
    // One step out it comes after Two.
    await waitFor(() => expect(row("One")).not.toHaveAttribute("aria-busy"));
    const out = held("One");
    out.over(row("Inner"), { part: 0.9, x: 6 + 16 });
    out.drop();
    await waitFor(() => expect(sent()).toHaveLength(2));
    expect(sent()[1]?.body).toMatchObject({
      parent: general,
      order: { to: "after", page_id: page(2) },
    });
  });

  it("leaves focus on the page that was dragged, so the keys go on from it", async () => {
    const { held } = await open();
    const one = held("One");
    one.over(row("Three"), { part: 0.9 });
    one.drop();
    await waitFor(() => expect(document.activeElement).toBe(row("One")));
    const again = held("Two");
    again.cancel();
    await waitFor(() => expect(document.activeElement).toBe(row("Two")));
  });

  it("sends nothing when the drag is given up, or ends where no page can go", async () => {
    const { held, sent } = await open();
    const one = held("One");
    one.over(row("Three"), { part: 0.5 });
    one.cancel();
    const again = held("One");
    again.over(row("Locked"), { part: 0.5 });
    expect(row("Locked")).not.toHaveAttribute("data-drop");
    again.drop();
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(sent()).toEqual([]);
  });

  it("is not offered for a page the reader may not change, or one that is being renamed", async () => {
    const { user } = await open();
    expect(drag(row("Locked"))).toBeNull();
    act(() => row("One").focus());
    await user.keyboard("{F2}");
    expect(drag(row("One"))).toBeNull();
  });
});

describe("while a page is dragged", () => {
  it("keeps the rows where they are, and moves the page to the one that was aimed at", async () => {
    const { held, sent, say, api } = await open();
    api.mock({ [`GET ${P}`]: () => [aNode(0, { title: "New above" })] });
    const one = held("One");
    one.over(row("Three"), { part: 0.5 });
    // Somebody adds a page at the top while the page is held over Three.
    say({ type: "pages_changed", page_ids: [page(0)] });
    await waitFor(() => expect(api.calls(`GET ${P}`)).toHaveLength(1));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(rowNames()).toEqual(["Engineering", "One", "Two", "Three", "Locked"]);

    one.drop();
    await waitFor(() => expect(sent()).toHaveLength(1));
    expect(sent()[0]?.body).toMatchObject({ parent: { in: "page", page_id: page(3) } });
    // What happened meanwhile shows once the page is let go.
    await waitFor(() => expect(rowNames()).toContain("New above"));
  });

  it("says so and moves nothing when the place it is dropped on is gone", async () => {
    const { held, sent, say } = await open();
    const one = held("One");
    one.over(row("Three"), { part: 0.9 });
    act(() => say({ type: "pages_removed", page_ids: [page(3)] }));
    expect(rowNames()).toContain("Three");

    one.drop();
    expect(
      await screen.findByRole("heading", { name: "That place is no longer there.", hidden: true }),
    ).toBeInTheDocument();
    expect(rowNames()).not.toContain("Three");
    expect(sent()).toEqual([]);
  });

  it("shows what happened meanwhile when the drag is given up", async () => {
    const { held, say } = await open();
    const one = held("One");
    act(() => say({ type: "pages_removed", page_ids: [page(3)] }));
    expect(rowNames()).toContain("Three");
    one.cancel();
    expect(rowNames()).not.toContain("Three");
  });
});
