import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { Invite } from "@/api/types";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";
import { daysFromNow, testId } from "@/test/ids";
import { renderApp } from "@/test/render-app";

import { anaAs, anInvite, queryToast, remembered } from "../test-data";

const W = "/api/workspaces/{workspace_id}";
const path = "/w/family/settings/invites";
const workspace_id = testId("WorkspaceId", 1);
const secret = "ab".repeat(32);
const url = `https://notes.example.org/invite#${secret}`;

const pending = anInvite();
const expired = anInvite({
  id: testId("InviteId", 2),
  label: "Old one",
  expires_at: daysFromNow(-2),
  status: { status: "expired" },
});
const accepted = anInvite({
  id: testId("InviteId", 3),
  label: "",
  grant: { kind: "workspace", role: "guest" },
  status: {
    status: "accepted",
    at: daysFromNow(-1),
    by: { user_id: testId("UserId", 4), display_name: "Gus" },
  },
});

function serve(more: MockHandlers = {}) {
  let invites: Invite[] = [pending, expired, accepted];
  const api = mockApi({
    "GET /api/session": () => anaAs("admin"),
    [`GET ${W}/invites`]: () => invites,
    ...more,
  });
  return {
    api,
    change: (next: Invite[]) => {
      invites = next;
    },
  };
}

const row = (name: string) => screen.findByRole("row", { name: new RegExp(`^${name}`) });

async function choose(user: UserEvent, name: string, action: string) {
  await user.click(within(await row(name)).getByRole("button", { name: /^Actions for/ }));
  await user.click(await screen.findByRole("menuitem", { name: action }));
}

describe("the list of invites", () => {
  it("says when invites stop working by themselves", async () => {
    serve();
    renderApp(path);
    expect(
      await screen.findByText(
        /An invite stops working when the person who made it is no longer an admin here\./,
      ),
    ).toBeInTheDocument();
  });

  it("shows each invite with its role and its state", async () => {
    serve();
    renderApp(path);
    const table = await screen.findByRole("table", { name: "Invites to Family" });
    expect(within(table).getAllByRole("row")).toHaveLength(4);

    const first = await row("For Dee");
    expect(first).toHaveTextContent("Member");
    expect(within(first).getByText("Pending")).toBeInTheDocument();
    expect(first).toHaveTextContent(/works until/);

    expect(within(await row("Old one")).getByText("Expired")).toBeInTheDocument();

    const used = await row("No note");
    expect(used).toHaveTextContent("Guest");
    expect(within(used).getByText("Accepted")).toBeInTheDocument();
    expect(used).toHaveTextContent(/by Gus/);
  });

  it("offers each invite only what can still be done with it", async () => {
    const user = userEvent.setup();
    serve();
    renderApp(path);

    await user.click(within(await row("For Dee")).getByRole("button", { name: /^Actions for/ }));
    const items = (await screen.findAllByRole("menuitem")).map((item) => item.textContent);
    expect(items).toEqual(["Make a new link…", "Revoke…"]);
    await user.keyboard("{Escape}");

    await user.click(within(await row("Old one")).getByRole("button", { name: /^Actions for/ }));
    expect((await screen.findAllByRole("menuitem")).map((item) => item.textContent)).toEqual([
      "Remove from the list",
    ]);
    await user.keyboard("{Escape}");

    expect(
      within(await row("No note")).queryByRole("button", { name: /^Actions for/ }),
    ).not.toBeInTheDocument();
  });

  it("says what an invite is when there is none", async () => {
    const { change } = serve();
    change([]);
    renderApp(path);
    expect(await screen.findByText("No invites yet")).toBeInTheDocument();
  });
});

describe("a new invite", () => {
  async function create(user: UserEvent) {
    await user.click(await screen.findByRole("button", { name: "New invite" }));
    const form = await screen.findByRole("dialog", { name: "New invite" });
    await user.type(within(form).getByLabelText("Note"), "For Eli");
    await user.click(within(form).getByRole("combobox", { name: "Role" }));
    await user.click(await screen.findByRole("option", { name: "Guest" }));
    await user.click(within(form).getByRole("combobox", { name: "The link works for" }));
    await user.click(await screen.findByRole("option", { name: "30 days" }));
    await user.click(within(form).getByRole("button", { name: "Create invite" }));
  }

  it("sends exactly what was chosen, and shows the link once", async () => {
    const user = userEvent.setup();
    const made = anInvite({ id: testId("InviteId", 9), label: "For Eli" });
    const { api, change } = serve({
      [`POST ${W}/invites`]: () => {
        change([made, pending]);
        return { invite: made, link: { url, expires_at: made.expires_at } };
      },
    });
    const { queryClient } = renderApp(path);

    await create(user);

    const shown = await screen.findByRole("dialog", { name: "Copy the invite link" });
    expect(within(shown).getByLabelText("Invite link")).toHaveValue(url);
    expect(shown).toHaveTextContent("This link is shown only this once.");
    expect(api.calls(`POST ${W}/invites`)).toEqual([
      {
        path: { workspace_id },
        query: {},
        body: { role: "guest", label: "For Eli", lifetime: "month" },
      },
    ]);
    // Nothing but this dialog holds it.
    expect(remembered(queryClient)).not.toContain(secret);

    await user.click(within(shown).getByRole("button", { name: "I have copied it" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(document.body.innerHTML).not.toContain(secret);
    expect(await row("For Eli")).toBeInTheDocument();
  });

  it("keeps the link on the screen when the address changes, as with Back", async () => {
    const user = userEvent.setup();
    serve({
      [`POST ${W}/invites`]: () => ({
        invite: pending,
        link: { url, expires_at: pending.expires_at },
      }),
    });
    const { router } = renderApp(path);

    await user.click(await screen.findByRole("button", { name: "New invite" }));
    await user.click(await screen.findByRole("button", { name: "Create invite" }));
    const shown = await screen.findByRole("dialog", { name: "Copy the invite link" });

    // It never arrives, so there is nothing to wait for.
    act(() => void router.navigate({ to: "/account/profile" }));

    expect(await within(shown).findByRole("alert")).toHaveTextContent(
      "Close without the link? It cannot be shown again.",
    );
    expect(router.state.location.pathname).toBe(path);
    expect(within(shown).getByLabelText("Invite link")).toHaveValue(url);
  });

  it("takes the form away the moment the link is there, not when the list is back", async () => {
    const user = userEvent.setup();
    let asked = 0;
    serve({
      [`POST ${W}/invites`]: () => ({
        invite: pending,
        link: { url, expires_at: pending.expires_at },
      }),
      // The list after the invite was made never arrives.
      [`GET ${W}/invites`]: () => {
        asked += 1;
        return asked === 1 ? [pending] : new Promise(() => undefined);
      },
    });
    renderApp(path);

    await user.click(await screen.findByRole("button", { name: "New invite" }));
    await user.click(await screen.findByRole("button", { name: "Create invite" }));

    expect(await screen.findByRole("dialog", { name: "Copy the invite link" })).toBeInTheDocument();
    // Not behind the link either, where a second tap would land on it.
    expect(screen.queryByRole("dialog", { name: "New invite", hidden: true })).toBeNull();
    expect(screen.queryByRole("button", { name: "Create invite", hidden: true })).toBeNull();
  });

  it("starts as a member's invite for a week, with an empty note", async () => {
    const user = userEvent.setup();
    const { api } = serve({
      [`POST ${W}/invites`]: () => ({
        invite: pending,
        link: { url, expires_at: pending.expires_at },
      }),
    });
    renderApp(path);

    await user.click(await screen.findByRole("button", { name: "New invite" }));
    const form = await screen.findByRole("dialog", { name: "New invite" });
    expect(form).toHaveTextContent("Reads and writes in the spaces they belong to.");
    await user.click(within(form).getByRole("button", { name: "Create invite" }));

    await screen.findByRole("dialog", { name: "Copy the invite link" });
    expect(api.calls(`POST ${W}/invites`)[0]?.body).toEqual({
      role: "member",
      label: "",
      lifetime: "week",
    });
  });
});

describe("a new link for an invite", () => {
  it("asks first, because the old link dies, and then shows the new one once", async () => {
    const user = userEvent.setup();
    const { api } = serve({
      [`POST ${W}/invites/{invite_id}/link`]: () => ({ url, expires_at: pending.expires_at }),
    });
    const { queryClient } = renderApp(path);

    await choose(user, "For Dee", "Make a new link…");
    const dialog = await screen.findByRole("alertdialog", {
      name: "Make a new link for “For Dee”?",
    });
    expect(dialog).toHaveTextContent("The link you gave out before stops working at once.");
    expect(api.calls(`POST ${W}/invites/{invite_id}/link`)).toEqual([]);
    await user.click(within(dialog).getByRole("button", { name: "Make new link" }));

    const shown = await screen.findByRole("dialog", { name: "Copy the invite link" });
    expect(within(shown).getByLabelText("Invite link")).toHaveValue(url);
    expect(api.calls(`POST ${W}/invites/{invite_id}/link`)).toEqual([
      { path: { workspace_id, invite_id: pending.id }, query: {}, body: null },
    ]);
    expect(remembered(queryClient)).not.toContain(secret);
    // The invite counts as made by the viewer now, so the list is asked for again.
    expect(api.calls(`GET ${W}/invites`)).toHaveLength(2);
  });

  it("says what to do when the invite was used or ran out meanwhile", async () => {
    const user = userEvent.setup();
    serve({ [`POST ${W}/invites/{invite_id}/link`]: () => apiFailure("conflict") });
    renderApp(path);

    await choose(user, "For Dee", "Make a new link…");
    const dialog = await screen.findByRole("alertdialog");
    await user.click(within(dialog).getByRole("button", { name: "Make new link" }));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "This invite was accepted or has run out in the meantime. Make a new invite instead.",
    );
    expect(queryToast("Mocked conflict")).not.toBeInTheDocument();
  });

  it("says that the invite is gone when somebody else revoked it", async () => {
    const user = userEvent.setup();
    serve({ [`POST ${W}/invites/{invite_id}/link`]: () => apiFailure("not_found") });
    renderApp(path);

    await choose(user, "For Dee", "Make a new link…");
    const dialog = await screen.findByRole("alertdialog");
    await user.click(within(dialog).getByRole("button", { name: "Make new link" }));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "This invite is gone: someone has revoked it in the meantime. Make a new invite instead.",
    );
    expect(queryToast("Mocked not_found")).not.toBeInTheDocument();
  });
});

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
      "The invite was not removed. Something went wrong on the server. Try again.",
    );
    expect(await row("Old one")).toBeInTheDocument();
    expect(queryToast("Something went wrong on the server. Try again.")).not.toBeInTheDocument();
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
