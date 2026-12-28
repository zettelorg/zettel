import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { apiFailure } from "@/test/api-mock";
import { daysFromNow, testId } from "@/test/ids";
import { renderApp } from "@/test/render-app";

import { anInvite, queryToast } from "../test-data";
import {
  accepted,
  choose,
  expired,
  path,
  pending,
  row,
  serve,
  W,
  workspace_id,
} from "./invites-setup";

describe("revoking", () => {
  it("asks first, and takes the invite off the list once the server has", async () => {
    const user = userEvent.setup();
    const { api, change } = serve({
      [`DELETE ${W}/invites/{invite_id}`]: () => {
        change([expired, accepted]);
        return null;
      },
    });
    renderApp(path);

    await choose(user, "For Dee", "Revoke…");
    const dialog = await screen.findByRole("alertdialog", { name: "Revoke the invite “For Dee”?" });
    expect(dialog).toHaveTextContent("Its link stops working at once. This cannot be undone");
    // Still listed behind the dialog: nothing is shown as gone before it is.
    expect(screen.getByText("For Dee")).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Revoke invite" }));

    await waitFor(() =>
      expect(screen.queryByRole("row", { name: /^For Dee/ })).not.toBeInTheDocument(),
    );
    expect(api.calls(`DELETE ${W}/invites/{invite_id}`)).toEqual([
      { path: { workspace_id, invite_id: pending.id }, query: {}, body: null },
    ]);
  });

  it("says that there is nothing to revoke once the invite was accepted, and what to do instead", async () => {
    const user = userEvent.setup();
    const { api, change } = serve({
      [`DELETE ${W}/invites/{invite_id}`]: () => {
        change([{ ...pending, status: { status: "accepted", at: daysFromNow(0), by: null } }]);
        return apiFailure("conflict");
      },
    });
    renderApp(path);

    await choose(user, "For Dee", "Revoke…");
    const dialog = await screen.findByRole("alertdialog");
    await user.click(within(dialog).getByRole("button", { name: "Revoke invite" }));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "This invite has been accepted in the meantime, so there is nothing left to revoke. To take the person out again, remove them on the Members page.",
    );
    expect(queryToast("Mocked conflict")).not.toBeInTheDocument();
    // Behind the dialog the list says so as well.
    expect(api.calls(`GET ${W}/invites`)).toHaveLength(2);
    expect(screen.getByText("Accepted")).toBeInTheDocument();
  });

  it("takes an expired one that is gone already off the list without a word", async () => {
    const user = userEvent.setup();
    const { change } = serve({
      [`DELETE ${W}/invites/{invite_id}`]: () => {
        change([pending, accepted]);
        return apiFailure("not_found");
      },
    });
    renderApp(path);

    await choose(user, "Old one", "Remove from the list");

    await waitFor(() =>
      expect(screen.queryByRole("row", { name: /^Old one/ })).not.toBeInTheDocument(),
    );
    expect(queryToast("Mocked not_found")).not.toBeInTheDocument();
  });

  it("says above the list why an expired one could not be removed", async () => {
    const user = userEvent.setup();
    serve({ [`DELETE ${W}/invites/{invite_id}`]: () => apiFailure("unavailable") });
    renderApp(path);

    await choose(user, "Old one", "Remove from the list");

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "We don't know if the invite “Old one” was removed. The server did not say. What is shown here was asked for again: check it before you do anything else.",
    );
    expect(await row("Old one")).toBeInTheDocument();
    expect(queryToast("Something went wrong on the server. Try again.")).not.toBeInTheDocument();
  });

  it("says it for each of two expired ones that could not be removed", async () => {
    const user = userEvent.setup();
    const older = anInvite({
      id: testId("InviteId", 7),
      label: "Older still",
      expires_at: daysFromNow(-9),
      status: { status: "expired" },
    });
    const { change } = serve({
      [`DELETE ${W}/invites/{invite_id}`]: () => apiFailure("unavailable"),
    });
    change([expired, older]);
    renderApp(path);

    await choose(user, "Old one", "Remove from the list");
    await choose(user, "Older still", "Remove from the list");

    expect(
      await screen.findByText(/^We don't know if the invite “Older still” was removed\./),
    ).toBeVisible();
    expect(screen.getByText(/^We don't know if the invite “Old one” was removed\./)).toBeVisible();
  });

  it("removes an expired one without asking: nothing is lost", async () => {
    const user = userEvent.setup();
    const { api, change } = serve({
      [`DELETE ${W}/invites/{invite_id}`]: () => {
        change([pending, accepted]);
        return null;
      },
    });
    renderApp(path);

    await choose(user, "Old one", "Remove from the list");

    await waitFor(() =>
      expect(screen.queryByRole("row", { name: /^Old one/ })).not.toBeInTheDocument(),
    );
    expect(api.calls(`DELETE ${W}/invites/{invite_id}`)[0]?.path).toEqual({
      workspace_id,
      invite_id: expired.id,
    });
  });
});
