import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { PagePublicLinks } from "@/api/types";
import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { testId } from "@/test/ids";
import { atTop } from "@/test/pages";
import { aPublicLink } from "@/test/sharing";

import { drag } from "./drag-testing";
import { linkedFrom } from "./PublicConfirm";
import { aChild, aNode } from "./testing";
import { aPage, mine, openTree, P, row } from "./view-testing";

vi.mock("@atlaskit/pragmatic-drag-and-drop/element/adapter", async () => {
  const { fakeAdapter } = await import("./drag-testing");
  return fakeAdapter;
});

const page = (n: number) => testId("PageId", n);
const moves = `POST ${P}/{page_id}/move`;

const linked: PagePublicLinks = { allowed: "yes", items: [aPublicLink()], next: null, above: [] };

// Engineering: Plan (1, public) > Budget (2, public); Notes (4). Private: Diary (5).
const family = [
  aNode(1, { title: "Plan", is_public: true }),
  aChild(2, 1, { title: "Budget", is_public: true }),
  aNode(4, { title: "Notes" }),
  aNode(5, { title: "Diary", ...atTop(mine.id) }),
];

/** A server that moves Notes below Plan only once the person has said yes to what it asks. */
const asking = (needs: readonly ("access" | "public")[]): MockHandlers => ({
  [moves]: ({ query, body }) => {
    if (needs.includes("access") && body.access_change !== "accept") {
      return apiFailure("access_would_change");
    }
    if (needs.includes("public") && query["public"] !== "accept") {
      return apiFailure("would_be_public");
    }
    return aPage(aChild(4, 1, { title: "Notes", is_public: true }));
  },
  [`GET ${P}/{page_id}/public-links`]: () => linked,
});

async function moveTo(
  user: Awaited<ReturnType<typeof openTree>>["user"],
  name: string,
  place: string,
) {
  fireEvent.contextMenu(row(name));
  await user.click(await screen.findByRole("menuitem", { name: "Move to…" }));
  const places = await screen.findByRole("tree", { name: "Where to" });
  await user.click(within(places).getByRole("treeitem", { name: place }));
}

/** A row of the tree, also while a dialog over it hides the tree from screen readers. */
const under = (name: string) => screen.getByRole("treeitem", { name, hidden: true });

const sent = (api: Awaited<ReturnType<typeof openTree>>["api"]) =>
  api.calls(moves).map(({ query, body }) => ({ ...query, ...body }));

describe("the page whose link will show a page", () => {
  it("is the place itself when it has a link, by its title", () => {
    expect(linkedFrom(linked, "Plan")).toBe("“Plan”");
  });

  it("is a page above the place otherwise, as far as the reader may know it", () => {
    const above = (one: PagePublicLinks["above"][number]): PagePublicLinks => ({
      ...linked,
      items: [],
      above: [one],
    });
    expect(linkedFrom(above({ kind: "page", page_id: page(9), title: "Roadmap" }), "Plan")).toBe(
      "“Roadmap”",
    );
    expect(linkedFrom(above({ kind: "hidden_page" }), "Plan")).toBe("a page above it");
  });

  it("is the page above when the link of the place shows that page alone", () => {
    const alone = aPublicLink({ settings: { name: null, shows: "page", ends_at: null } });
    const roadmap = { kind: "page", page_id: page(9), title: "Roadmap" } as const;
    // What comes below Plan is shown by the link of Roadmap: the one of Plan does not reach it.
    const only = (above: PagePublicLinks["above"]): PagePublicLinks => ({
      allowed: "yes",
      items: [alone],
      next: null,
      above,
    });
    expect(linkedFrom(only([roadmap]), "Plan")).toBe("“Roadmap”");
    expect(linkedFrom({ ...linked, above: [roadmap] }, "Plan")).toBe("“Plan”");
    // One link of several that shows what is below the place is enough.
    expect(linkedFrom({ ...only([roadmap]), items: [alone, aPublicLink()] }, "Plan")).toBe(
      "“Plan”",
    );
    expect(linkedFrom(only([{ kind: "hidden_page" }]), "Plan")).toBe("a page above it");
  });

  it("has no name while nothing is known, and for a page without a title", () => {
    expect(linkedFrom(undefined, "Plan")).toBe("a page above it");
    expect(linkedFrom(linked, undefined)).toBe("a page above it");
    expect(linkedFrom(linked, "")).toBe("a page above it");
  });
});

describe("a move that puts a page where a public link shows it", () => {
  const QUESTION = "Make “Notes” public?";

  it("is asked about, names the page with the link, and moves nothing before the yes", async () => {
    const { user, api } = await openTree({ pages: family, more: asking(["public"]) });
    await moveTo(user, "Notes", "Plan");
    const question = await screen.findByRole("alertdialog", { name: QUESTION });
    // At once: the question is not put before it can name the page.
    expect(question).toHaveTextContent(
      "Anybody with the link of “Plan” will be able to read “Notes” and the pages below it, without an account. Pages below it that are restricted are not shown.",
    );
    // It is back where it was, and no toast says that something failed.
    expect(under("Notes")).toHaveAttribute("aria-level", under("Plan").getAttribute("aria-level"));
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(sent(api)).toEqual([expect.objectContaining({ public: "ask", access_change: "ask" })]);

    await user.click(within(question).getByRole("button", { name: "Move and make public" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(sent(api)[1]).toMatchObject({
      public: "accept",
      access_change: "ask",
      parent_page_id: page(1),
    });
    await waitFor(() => expect(row("Notes")).toHaveAccessibleDescription("Public"));
    expect(row("Notes")).not.toHaveAttribute("aria-level", row("Plan").getAttribute("aria-level"));
  });

  it("is not asked before the server has said whose link it is, and then names it at once", async () => {
    const answer = deferred();
    const { user, api } = await openTree({
      pages: family,
      more: {
        ...asking(["public"]),
        [`GET ${P}/{page_id}/public-links`]: async () => {
          await answer.promise;
          return linked;
        },
      },
    });
    await moveTo(user, "Notes", "Plan");
    await waitFor(() => expect(api.calls(`GET ${P}/{page_id}/public-links`)).toHaveLength(1));
    // No question with "a page above it" that turns into another one under the reader.
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
    answer.resolve();
    const question = await screen.findByRole("alertdialog", { name: QUESTION });
    expect(question).toHaveTextContent("Anybody with the link of “Plan” will be able to read");
  });

  it("asks anew whose link it is, whatever an older answer said", async () => {
    let asked: PagePublicLinks = { allowed: "yes", items: [], next: null, above: [] };
    const { user } = await openTree({
      pages: family,
      more: { ...asking(["public"]), [`GET ${P}/{page_id}/public-links`]: () => asked },
    });
    await moveTo(user, "Notes", "Plan");
    const first = await screen.findByRole("alertdialog", { name: QUESTION });
    expect(first).toHaveTextContent("Anybody with the link of a page above it will be able");
    await user.click(within(first).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());

    asked = linked;
    await moveTo(user, "Notes", "Plan");
    const second = await screen.findByRole("alertdialog", { name: QUESTION });
    expect(second).toHaveTextContent("Anybody with the link of “Plan” will be able to read");
  });

  it("is asked about when the page is dragged there", async () => {
    const { api } = await openTree({ pages: family, more: asking(["public"]) });
    const going = drag(row("Notes"));
    if (going === null) throw new Error("Notes cannot be dragged");
    going.over(row("Plan"), { part: 0.5 });
    going.drop();
    expect(await screen.findByRole("alertdialog", { name: QUESTION })).toBeInTheDocument();
    expect(sent(api)).toHaveLength(1);
  });

  it("leaves the page where it is when the person says no", async () => {
    const { user, api } = await openTree({ pages: family, more: asking(["public"]) });
    await moveTo(user, "Notes", "Plan");
    const question = await screen.findByRole("alertdialog", { name: QUESTION });
    await user.click(within(question).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(sent(api)).toHaveLength(1);
    expect(row("Notes")).toHaveAttribute("aria-level", row("Plan").getAttribute("aria-level"));
  });

  it("comes after the question about who can open the page, and keeps that yes", async () => {
    const { user, api } = await openTree({ pages: family, more: asking(["access", "public"]) });
    await moveTo(user, "Diary", "Plan");
    const first = await screen.findByRole("alertdialog", { name: /^Move “Diary” to/ });
    await user.click(within(first).getByRole("button", { name: "Move" }));
    const second = await screen.findByRole("alertdialog", { name: "Make “Diary” public?" });
    // The first question is answered, and is not said to have failed.
    expect(screen.getAllByRole("alertdialog")).toHaveLength(1);
    expect(screen.queryByText(/was not moved/)).not.toBeInTheDocument();
    await user.click(within(second).getByRole("button", { name: "Move and make public" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(sent(api).map(({ public: consent, access_change }) => [access_change, consent])).toEqual(
      [
        ["ask", "ask"],
        ["accept", "ask"],
        ["accept", "accept"],
      ],
    );
  });

  it("names no page to somebody who may not ask about the links of the place", async () => {
    const { user } = await openTree({
      pages: family,
      more: {
        ...asking(["public"]),
        [`GET ${P}/{page_id}/public-links`]: () => apiFailure("forbidden"),
      },
    });
    await moveTo(user, "Notes", "Plan");
    const question = await screen.findByRole("alertdialog", { name: QUESTION });
    expect(question).toHaveTextContent("Anybody with the link of a page above it will be able");
    // That the name could not be had is no failure of anything.
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("says the server's words where the place is public and the person has not full access", async () => {
    const { user } = await openTree({
      pages: family,
      more: {
        [moves]: () =>
          apiFailure("forbidden", {
            message:
              "anybody with a public link could read this page there, which takes full access to it",
          }),
      },
    });
    await moveTo(user, "Notes", "Plan");
    await waitFor(() =>
      expect(document.body).toHaveTextContent(
        "Anybody with a public link could read this page there, which takes full access to it",
      ),
    );
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
  });
});

describe("the mark of a public page in the tree", () => {
  it("is on every page that a link shows, and describes its row", async () => {
    const { user } = await openTree({ pages: family });
    row("Plan").focus();
    await user.keyboard("{ArrowRight}");
    for (const name of ["Plan", "Budget"]) {
      expect(row(name)).toHaveAccessibleDescription("Public");
      expect(
        within(row(name)).getByTitle(/^Anybody with the link can read this page/),
      ).toBeInTheDocument();
    }
    // The row is still named after the page alone.
    expect(row("Plan")).toHaveAccessibleName("Plan");
    for (const name of ["Notes", "Diary"]) {
      expect(within(row(name)).queryByText("Public")).not.toBeInTheDocument();
      expect(row(name)).not.toHaveAccessibleDescription();
    }
  });
});
