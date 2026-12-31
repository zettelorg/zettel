import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { PlaceNow } from "@/api/place";
import type { Page } from "@/api/types";
import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { testId, testTime } from "@/test/ids";
import { aPage, aPublicLink, ben, general } from "@/test/sharing";

import { budget, P, picker, plan, restore, row, serve, show } from "./testing";
import { atTop, detached, inPage } from "@/test/pages";

const restores = `POST ${P}/restore`;
const roadmap = testId("PageId", 9);

/** "Plan" as the server answers for it in the trash: it still says where it was. */
const inTrash = (place: PlaceNow): Page => ({
  ...aPage({ id: plan.id, ...place }),
  state: {
    state: "trashed",
    at: testTime("2026-12-22T10:00:00Z"),
    by: { user_id: ben, display_name: "Ben" },
  },
});

/** The pages themselves: "Plan" was at `place`, and "Roadmap" has a link that shows what is below it. */
const was = (place: PlaceNow): MockHandlers => ({
  [`GET ${P}`]: ({ path }) =>
    path.page_id === roadmap
      ? aPage({ id: roadmap, title: "Roadmap", ...atTop() })
      : inTrash(place),
  [`GET ${P}/public-links`]: () => ({
    allowed: "yes",
    items: [aPublicLink()],
    next: null,
    above: [],
  }),
});
const belowRoadmap = was(inPage(roadmap));

describe("restoring a page to where a public link shows it", () => {
  it("asks first, restores nothing before the yes, and sends that yes", async () => {
    const { api, change } = serve([plan], {
      ...belowRoadmap,
      [restores]: ({ query }) => {
        if (query["public"] !== "accept") return apiFailure("would_be_public");
        change([]);
        return aPage();
      },
    });
    const user = userEvent.setup();
    await show();
    await restore(user, "Plan");
    const question = await screen.findByRole("alertdialog", { name: "Make “Plan” public?" });
    // The page in the trash says where it was, and that place whose link shows it there.
    expect(question).toHaveTextContent(
      "Anybody with the link of “Roadmap” will be able to read “Plan” and the pages below it, without an account.",
    );
    expect(api.calls(restores)).toHaveLength(1);
    expect(screen.queryByText(/was not restored/)).not.toBeInTheDocument();

    await user.click(within(question).getByRole("button", { name: "Restore and make public" }));
    expect(await screen.findByText("Restored “Plan”")).toBeInTheDocument();
    expect(api.calls(restores)[1]).toMatchObject({
      query: { public: "accept" },
      body: { access_change: "ask" },
    });
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
  });

  it("names no page where the one above is not for the reader to know", async () => {
    const { api } = serve([plan], {
      ...was(detached()),
      [restores]: () => apiFailure("would_be_public"),
    });
    const user = userEvent.setup();
    await show();
    await restore(user, "Plan");
    const question = await screen.findByRole("alertdialog", { name: "Make “Plan” public?" });
    expect(question).toHaveTextContent("Anybody with the link of a page above it will be able");
    // Nobody was asked about the links of a page that has no name here.
    expect(api.calls(`GET ${P}/public-links`)).toHaveLength(0);
  });

  it("leaves the page in the trash when the person says no", async () => {
    const { api } = serve([plan], {
      ...belowRoadmap,
      [restores]: () => apiFailure("would_be_public"),
    });
    const user = userEvent.setup();
    await show();
    await restore(user, "Plan");
    const question = await screen.findByRole("alertdialog", { name: "Make “Plan” public?" });
    await user.click(within(question).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(api.calls(restores)).toHaveLength(1);
    expect(await row("Plan")).toBeInTheDocument();
  });

  it("asks after the question about who can open the page, and keeps that yes", async () => {
    const { api, change } = serve([budget], {
      [restores]: ({ query, body }) => {
        if (body.space_id !== undefined && body.access_change !== "accept") {
          return apiFailure("access_would_change");
        }
        if (query["public"] !== "accept") return apiFailure("would_be_public");
        change([]);
        return aPage();
      },
    });
    const user = userEvent.setup();
    await show();
    await restore(user, "Budget");
    const dialog = await screen.findByRole("dialog", { name: "Restore “Budget”" });
    await user.click(await (await picker(dialog)).findByRole("treeitem", { name: "General" }));
    await user.click(within(dialog).getByRole("button", { name: "Restore here" }));
    const first = await screen.findByRole("alertdialog", { name: "Restore “Budget” to General?" });
    await user.click(within(first).getByRole("button", { name: "Restore" }));

    const second = await screen.findByRole("alertdialog", { name: "Make “Budget” public?" });
    // The first yes brought a question and no failure.
    expect(screen.queryByText(/was not restored/)).not.toBeInTheDocument();
    await user.click(within(second).getByRole("button", { name: "Restore and make public" }));
    expect(await screen.findByText("Restored “Budget”")).toBeInTheDocument();
    // Each yes is sent with the ones before it: the second question does not lose the first.
    expect(
      api.calls(restores).map(({ query, body }) => ({ public: query["public"] ?? "ask", body })),
    ).toMatchObject([
      { public: "ask", body: { access_change: "ask" } },
      { public: "ask", body: { access_change: "accept" } },
      { public: "accept", body: { access_change: "accept" } },
    ]);
    expect(api.calls(restores).at(-1)?.body).toEqual({
      space_id: general,
      position: "last",
      access_change: "accept",
    });
  });
});
