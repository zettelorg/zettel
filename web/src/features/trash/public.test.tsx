import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { apiFailure } from "@/test/api-mock";
import { aPage, general } from "@/test/sharing";

import { budget, P, picker, plan, restore, row, serve, show } from "./testing";

const restores = `POST ${P}/restore`;

describe("restoring a page to where a public link shows it", () => {
  it("asks first, restores nothing before the yes, and sends that yes", async () => {
    const { api, change } = serve([plan], {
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
    // Where it was is not known here, so the page with the link has no name.
    expect(question).toHaveTextContent(
      "Anybody with the link of a page above it will be able to read “Plan” and the pages below it, without an account.",
    );
    expect(api.calls(restores)).toHaveLength(1);
    expect(screen.queryByText(/was not restored/)).not.toBeInTheDocument();

    await user.click(within(question).getByRole("button", { name: "Restore and make public" }));
    expect(await screen.findByText("Restored “Plan”")).toBeInTheDocument();
    expect(api.calls(restores)[1]).toMatchObject({
      query: { public: "accept" },
      body: { to: "original" },
    });
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
  });

  it("leaves the page in the trash when the person says no", async () => {
    const { api } = serve([plan], { [restores]: () => apiFailure("would_be_public") });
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
        if (body.to === "into" && body.access_change !== "accept") {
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
      to: "into",
      parent: { in: "space", space_id: general },
      access_change: "accept",
    });
  });
});
