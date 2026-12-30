import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { Page } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { settle } from "@/test/rest";

import { aChild, aNode, asMade } from "./testing";
import { addressOf, aPage, engineering, mine, openTree, P, row, rowNames } from "./view-testing";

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

describe("two moves that both change who can open a page", () => {
  it("are asked about one after the other, each for its own page", async () => {
    const replies = [held<ReturnType<typeof apiFailure>>(), held<ReturnType<typeof apiFailure>>()];
    const { user, api } = await openTree({ pages: family });
    api.mock({
      [`POST ${P}/{page_id}/move`]: ({ body }) =>
        body.access_change === "accept"
          ? aPage(aNode(1, { title: "Plan", ...inPrivate }))
          : (replies[api.calls(`POST ${P}/{page_id}/move`).length - 1]?.promise ??
            apiFailure("access_would_change")),
    });
    const moveToPrivate = async (name: string) => {
      fireEvent.contextMenu(row(name));
      await user.click(await screen.findByRole("menuitem", { name: "Move to…" }));
      const places = await screen.findByRole("tree", { name: "Where to" });
      await user.click(within(places).getByRole("treeitem", { name: "Private" }));
      await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    };
    // Both are on their way, the second behind the first, when the first is refused.
    await moveToPrivate("Plan");
    await moveToPrivate("Notes");
    replies[0]?.release(apiFailure("access_would_change"));
    const first = await screen.findByRole("alertdialog", { name: /^Move “Plan” to/ });
    replies[1]?.release(apiFailure("access_would_change"));
    await waitFor(() => expect(api.calls(`POST ${P}/{page_id}/move`)).toHaveLength(2));
    await settle();
    // The question on screen is still the first one, whatever was refused after it.
    expect(screen.getByRole("alertdialog")).toHaveAccessibleName(/^Move “Plan” to/);

    await user.click(within(first).getByRole("button", { name: "Move" }));
    const second = await screen.findByRole("alertdialog", { name: /^Move “Notes” to/ });
    expect(api.calls(`POST ${P}/{page_id}/move`)[2]).toMatchObject({
      path: { page_id: page(1) },
      body: { access_change: "accept" },
    });
    await user.click(within(second).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(api.calls(`POST ${P}/{page_id}/move`)).toHaveLength(3);
  });
});

describe("a question about a move", () => {
  const refusing = { [`POST ${P}/{page_id}/move`]: () => apiFailure("access_would_change") };
  const moveTo = async (
    user: Awaited<ReturnType<typeof openTree>>["user"],
    name: string,
    place: string,
  ) => {
    fireEvent.contextMenu(screen.getByRole("treeitem", { name, hidden: true }));
    await user.click(await screen.findByRole("menuitem", { name: "Move to…" }));
    const places = await screen.findByRole("tree", { name: "Where to" });
    await user.click(within(places).getByRole("treeitem", { name: place }));
  };

  it("goes when its page is taken away, and is not asked about a page without a name", async () => {
    const { user, say } = await openTree({ pages: family, more: refusing });
    await moveTo(user, "Plan", "Private");
    await screen.findByRole("alertdialog", { name: /^Move “Plan” to/ });
    act(() => say({ type: "pages_removed", page_ids: [page(1)] }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
  });

  it("stays on screen when the same page is moved again, and the next one comes after it", async () => {
    const replies = [held<ReturnType<typeof apiFailure>>(), held<ReturnType<typeof apiFailure>>()];
    const { user, api } = await openTree({ pages: family });
    api.mock({
      [`POST ${P}/{page_id}/move`]: () =>
        replies[api.calls(`POST ${P}/{page_id}/move`).length - 1]?.promise ??
        apiFailure("access_would_change"),
    });
    await moveTo(user, "Plan", "Private");
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await moveTo(user, "Plan", "Engineering");
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    replies[0]?.release(apiFailure("access_would_change"));
    const first = await screen.findByRole("alertdialog", {
      name: "Move “Plan” to your private space?",
    });
    replies[1]?.release(apiFailure("access_would_change"));
    await waitFor(() => expect(api.calls(`POST ${P}/{page_id}/move`)).toHaveLength(2));
    await settle();
    expect(screen.getByRole("alertdialog")).toHaveAccessibleName(
      "Move “Plan” to your private space?",
    );

    await user.click(within(first).getByRole("button", { name: "Cancel" }));
    expect(
      await screen.findByRole("alertdialog", { name: "Move “Plan” to Engineering?" }),
    ).toBeInTheDocument();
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

  it("shows the title that was typed when it is not saved, and has it in the field the next time", async () => {
    const { user } = await openTree({
      pages: family,
      more: { [`PATCH ${P}/{page_id}`]: () => apiFailure("unavailable") },
    });
    act(() => row("Notes").focus());
    await user.keyboard("{F2}Minutes of May{Enter}");
    const said = await screen.findAllByText(/You typed “Minutes of May”/);
    expect(said.length).toBeGreaterThan(0);
    act(() => screen.getByRole("treeitem", { name: "Notes" }).focus());
    await user.keyboard("{F2}");
    expect(screen.getByRole("textbox", { name: "Title of the page" })).toHaveValue(
      "Minutes of May",
    );
    await user.keyboard("{Escape}");
  });

  it("does not replace a title that somebody gave the page meanwhile, and says so", async () => {
    const { user, api } = await openTree({
      pages: family,
      more: { [`PATCH ${P}/{page_id}`]: () => apiFailure("title_changed") },
    });
    act(() => row("Notes").focus());
    await user.keyboard("{F2}Minutes{Enter}");
    expect(
      await screen.findByRole("heading", { name: /Somebody else gave this page/, hidden: true }),
    ).toBeInTheDocument();
    expect(api.calls(`PATCH ${P}/{page_id}`)[0]?.body).toEqual({
      edit: "set_title",
      title: "Minutes",
      expected: ["Notes"],
    });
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

  it("keeps what is being typed while other pages change", async () => {
    const { user, say } = await openTree({
      pages: family,
      more: { [`GET ${P}`]: () => [aNode(1, { title: "Plan B" })] },
    });
    act(() => row("Notes").focus());
    await user.keyboard("{F2}Shop");
    say({ type: "pages_changed", page_ids: [page(1)] });
    expect(await screen.findByRole("treeitem", { name: "Plan B" })).toBeInTheDocument();
    await user.keyboard("ping");
    act(() => say({ type: "pages_removed", page_ids: [page(5)] }));
    await user.keyboard(" list");
    expect(screen.getByRole("textbox", { name: "Title of the page" })).toHaveValue("Shopping list");
  });

  it.each(["{Enter}", "{Tab}"])(
    "leaves somebody else's new title alone when the field is left untouched with %s",
    async (key) => {
      const { user, say, api } = await openTree({
        pages: family,
        more: { [`GET ${P}`]: () => [aNode(4, { title: "Minutes" })] },
      });
      act(() => row("Notes").focus());
      await user.keyboard("{F2}");
      say({ type: "pages_changed", page_ids: [page(4)] });
      expect(await screen.findByRole("treeitem", { name: "Minutes" })).toBeInTheDocument();
      await user.keyboard(key);
      await waitFor(() => expect(screen.queryByRole("textbox")).not.toBeInTheDocument());
      expect(api.calls(`PATCH ${P}/{page_id}`)).toHaveLength(0);
      expect(row("Minutes")).toBeInTheDocument();
    },
  );

  it("sends nothing when the title that was typed is the one the field opened with", async () => {
    const { user, api } = await openTree({ pages: family });
    act(() => row("Notes").focus());
    await user.keyboard("{F2}Notes{Enter}");
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    expect(api.calls(`PATCH ${P}/{page_id}`)).toHaveLength(0);
  });

  it("makes a page in the private space from “New page”, and opens it", async () => {
    const made = aNode(9, { title: "", ...inPrivate });
    const { user, api, router } = await openTree({
      pages: family,
      more: { [`POST ${P}`]: () => asMade(aPage(made)) },
    });
    await user.click(screen.getByRole("button", { name: "New page" }));
    await waitFor(() => expect(router.state.location.pathname).toBe(addressOf(made)));
    expect(api.calls(`POST ${P}`)[0]?.body).toEqual({
      parent: { in: "space", space_id: mine.id },
      order: { to: "last" },
      title: "",
      icon: null,
    });
    // The address changes first, and the row follows when the page has been opened.
    await screen.findByRole("treeitem", { name: "Untitled", current: "page" });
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
      more: { [`POST ${P}`]: () => asMade(aPage(made)) },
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
      "Everyone who can open Engineering will be able to open this page, and so will the people this page is shared with separately.",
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
