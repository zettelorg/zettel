import { act, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { keys } from "@/api/keys";
import type { Page } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { setClientHeight } from "@/test/dom";
import { signedIn } from "@/test/people";
import { aPublicLink, general } from "@/test/sharing";

import { addressOf, open, P, plan, roadmap, serve, trashed, W } from "./testing";

const inTrash = trashed(plan);
const withLevel = (level: Page["node"]["level"]): Page => ({
  ...inTrash,
  node: { ...inTrash.node, level },
});

async function openTrashed(page: Page = inTrash, served = serve({ pages: [roadmap, page] })) {
  served.api.mock({ [`GET ${W}/trash`]: () => ({ items: [], next: null }) });
  const app = await open(addressOf(page.node, "plan"), served);
  await screen.findByText("This page is in the trash");
  return { ...app, served };
}

describe("a page in the trash", () => {
  it("says so, with who put it there and when, and cannot be changed", async () => {
    await openTrashed();
    expect(screen.getByRole("heading", { level: 1, name: "Plan" })).toBeInTheDocument();
    expect(screen.getByRole("note")).toHaveTextContent(/It was moved there .* by Ben/);
    expect(screen.queryByRole("textbox", { name: "Title" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Share" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Page actions" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /New page inside/ })).not.toBeInTheDocument();
    expect(document.title).toBe("Plan · Zettel");
    // What they may do with it is the banner's to say.
    expect(screen.queryByText(/You full access/)).not.toBeInTheDocument();
  });

  it("offers restoring to whoever may edit it, and deleting only with full access", async () => {
    await openTrashed(withLevel("edit"));
    expect(screen.getByRole("button", { name: "Restore" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Delete for good/ })).not.toBeInTheDocument();
  });

  it("tells a reader who can restore it, and offers them nothing", async () => {
    await openTrashed(withLevel("view"));
    expect(screen.getByRole("note")).toHaveTextContent(
      "Only somebody who can edit it can restore it.",
    );
    expect(screen.queryByRole("button", { name: "Restore" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /Delete for good/ })).not.toBeInTheDocument();
  });

  it("is restored to where it was, and is a page to work on again", async () => {
    const { user, served } = await openTrashed();
    served.api.mock({
      [`POST ${P}/restore`]: () => {
        served.change(plan);
        return plan;
      },
    });
    await user.click(screen.getByRole("button", { name: "Restore" }));
    expect(await screen.findByRole("textbox", { name: "Title" })).toHaveValue("Plan");
    expect(screen.queryByText("This page is in the trash")).not.toBeInTheDocument();
    // The button is gone with the banner: the focus is on the page again, and a reader hears it.
    await waitFor(() =>
      expect(screen.getByRole("heading", { level: 1, name: "Plan" })).toHaveFocus(),
    );
    expect(screen.getByText("This page was restored from the trash.")).toBeInTheDocument();
    expect(served.api.calls(`POST ${P}/restore`)[0]?.body).toEqual({ access_change: "ask" });
    expect(await screen.findByText("Restored “Plan”")).toBeInTheDocument();
  });

  it("asks before it is restored to where a public link shows it, and sends the yes", async () => {
    const { user, served } = await openTrashed();
    served.api.mock({
      [`POST ${P}/restore`]: ({ query }) => {
        if (query["public"] !== "accept") return apiFailure("would_be_public");
        served.change(plan);
        return plan;
      },
      [`GET ${P}/public-links`]: () => ({
        allowed: "yes",
        items: [aPublicLink()],
        next: null,
        above: [],
      }),
    });
    await user.click(screen.getByRole("button", { name: "Restore" }));
    const question = await screen.findByRole("alertdialog", { name: "Make “Plan” public?" });
    // It was below "Roadmap", which the page in the trash still says.
    expect(question).toHaveTextContent("Anybody with the link of “Roadmap” will be able to read");
    // Still in the trash, and nothing is said to have failed.
    expect(screen.getByText("This page is in the trash")).toBeInTheDocument();
    expect(screen.queryByText(/was not restored/)).not.toBeInTheDocument();
    await user.click(within(question).getByRole("button", { name: "Restore and make public" }));
    expect(await screen.findByRole("textbox", { name: "Title" })).toHaveValue("Plan");
    expect(served.api.calls(`POST ${P}/restore`)[1]).toMatchObject({
      query: { public: "accept" },
      body: { access_change: "ask" },
    });
  });

  it("stays in the trash on the screen until the server has restored it, and says a refusal", async () => {
    const { user, served } = await openTrashed();
    served.api.mock({ [`POST ${P}/restore`]: () => apiFailure("forbidden") });
    await user.click(screen.getByRole("button", { name: "Restore" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(/“Plan” was not restored\./);
    expect(screen.getByText("This page is in the trash")).toBeInTheDocument();
  });

  it("asks for a new place when the page above it is in the trash too", async () => {
    const { user, served } = await openTrashed();
    const sent: unknown[] = [];
    served.api.mock({
      [`POST ${P}/restore`]: ({ body }) => {
        sent.push(body);
        if (body.space_id === undefined) return apiFailure("parent_trashed");
        served.change(plan);
        return plan;
      },
    });
    await user.click(screen.getByRole("button", { name: "Restore" }));
    const dialog = await screen.findByRole("dialog", { name: "Restore “Plan”" });
    const places = await within(dialog).findByRole("tree", { name: "Where to" });
    act(() => {
      if (places.parentElement !== null) setClientHeight(places.parentElement, 300);
    });
    await user.click(within(places).getByRole("treeitem", { name: "General" }));
    await user.click(within(dialog).getByRole("button", { name: "Restore here" }));
    await waitFor(() => expect(sent).toHaveLength(2));
    expect(sent[1]).toEqual({
      space_id: general,
      position: "last",
      access_change: "ask",
    });
    expect(await screen.findByRole("textbox", { name: "Title" })).toHaveValue("Plan");
    await waitFor(() => expect(dialog).not.toBeInTheDocument());
  });

  it("is deleted for good after a question, and the trash is shown in its place", async () => {
    const { user, served, router } = await openTrashed();
    served.api.mock({
      [`DELETE ${P}`]: () => {
        served.remove(inTrash);
        return null;
      },
    });
    await user.click(screen.getByRole("button", { name: "Delete for good…" }));
    const question = await screen.findByRole("alertdialog", { name: "Delete “Plan” for good?" });
    expect(served.api.calls(`DELETE ${P}`)).toHaveLength(0);
    await user.click(within(question).getByRole("button", { name: "Delete for good" }));
    expect(await screen.findByRole("heading", { level: 1, name: "Trash" })).toBeInTheDocument();
    expect(served.api.calls(`DELETE ${P}`)).toHaveLength(1);
    expect(router.state.location.pathname).toBe("/w/family/trash");
  });

  it("leads to the trash also when the page is known to be gone before the trash is there", async () => {
    const { user, served, router, queryClient } = await openTrashed();
    // On the way to every screen it is asked who is signed in, when that may have changed.
    const session = deferred();
    served.api.mock({
      "GET /api/session": async () => {
        await session.promise;
        return signedIn();
      },
      [`DELETE ${P}`]: () => {
        served.remove(inTrash);
        void queryClient.invalidateQueries({ queryKey: keys.session });
        return null;
      },
    });
    await user.click(screen.getByRole("button", { name: "Delete for good…" }));
    const question = await screen.findByRole("alertdialog", { name: "Delete “Plan” for good?" });
    await user.click(within(question).getByRole("button", { name: "Delete for good" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/w/family/trash"));
    // Something asks for the page once more, and it goes from the screen when the server says "not found".
    served.say({ type: "pages_changed", page_ids: [plan.node.id] });
    await waitFor(() => expect(document.body).not.toHaveTextContent("Plan"));
    session.resolve();
    expect(await screen.findByRole("heading", { level: 1, name: "Trash" })).toBeInTheDocument();
    expect(router.state.location.pathname).toBe("/w/family/trash");
  });

  it("offers nothing on an answer that could not be asked for again", async () => {
    const { served } = await openTrashed();
    served.api.mock({ [`GET ${P}`]: () => apiFailure("unavailable") });
    served.say({ type: "pages_changed", page_ids: [plan.node.id] });
    expect(await screen.findByText(/This page could not be reloaded/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Restore" })).not.toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 1, name: "Plan" })).toBeInTheDocument();
  });
});
