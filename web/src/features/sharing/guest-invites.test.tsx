import { screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { Invite } from "@/api/types";
import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { daysFromNow, testId } from "@/test/ids";
import { listOf } from "@/test/lists";

import { ShareButton } from "./ShareButton";
import {
  aGuestInvite,
  P,
  page_id,
  renderInWorkspace,
  restricted,
  serveSharing,
  workspace_id,
} from "./testing";

const secret = "ab".repeat(32);
const url = `https://notes.example.org/invite#${secret}`;
const invite_id = testId("InviteId", 1);

function serve(invites: Invite[], more: MockHandlers = {}) {
  let now = invites;
  const served = serveSharing(restricted, {
    [`GET ${P}/guest-invites`]: () => listOf(now),
    ...more,
  });
  return {
    ...served,
    setInvites: (next: Invite[]) => {
      now = next;
    },
  };
}

async function open() {
  const user = userEvent.setup();
  const view = renderInWorkspace(<ShareButton page={page_id} isPublic={false} />);
  await user.click(await screen.findByRole("button", { name: "Share" }));
  const dialog = await screen.findByRole("dialog", { name: "Share “Plan”" });
  await within(dialog).findByRole("list", { name: "Who can open this page" });
  return { user, dialog, ...view };
}

async function typeAddress(user: UserEvent, dialog: HTMLElement, address: string) {
  await user.type(within(dialog).getByRole("textbox", { name: "Add people or groups" }), address);
}

describe("inviting a guest", () => {
  it("offers an invite for an address that belongs to nobody here", async () => {
    serve([]);
    const { user, dialog } = await open();
    await typeAddress(user, dialog, "dee@example.org");
    expect(
      await within(dialog).findByRole("button", { name: "Invite dee@example.org as a guest…" }),
    ).toBeInTheDocument();
    expect(dialog).toHaveTextContent(
      "Nobody here has this address. A guest invite lets one person open this page, and nothing else.",
    );
  });

  it("offers the member instead when the address is one of theirs", async () => {
    serve([]);
    const { user, dialog } = await open();
    await typeAddress(user, dialog, "cy@example.org");
    expect(await within(dialog).findByRole("button", { name: "Add Cy" })).toBeInTheDocument();
    expect(within(dialog).queryByRole("button", { name: /as a guest/ })).not.toBeInTheDocument();
  });

  it("offers a guest no more than edit, sends the choice, and shows the link once", async () => {
    const made = aGuestInvite({ id: testId("InviteId", 7) });
    const { api, setInvites } = serve([], {
      [`POST ${P}/guest-invites`]: () => {
        setInvites([made]);
        return { invite: made, link: { url, expires_at: made.expires_at } };
      },
    });
    const { user, dialog, queryClient } = await open();
    await typeAddress(user, dialog, "dee@example.org");
    await user.click(await within(dialog).findByRole("button", { name: /as a guest/ }));

    const form = await screen.findByRole("dialog", { name: "Invite a guest" });
    expect(within(form).getByLabelText("Note")).toHaveValue("dee@example.org");
    await user.click(within(form).getByRole("combobox", { name: "The guest" }));
    const offered = (await screen.findAllByRole("option")).map((option) => option.textContent);
    expect(offered).toEqual(["Can view", "Can comment", "Can edit"]);
    await user.click(screen.getByRole("option", { name: "Can comment" }));
    await user.click(within(form).getByRole("combobox", { name: "The link works for" }));
    await user.click(await screen.findByRole("option", { name: "30 days" }));
    await user.click(within(form).getByRole("button", { name: "Create invite" }));

    const shown = await screen.findByRole("dialog", { name: "Copy the invite link" });
    expect(within(shown).getByRole("textbox", { name: "Invite link" })).toHaveValue(url);
    expect(api.calls(`POST ${P}/guest-invites`)[0]).toMatchObject({
      path: { workspace_id, page_id },
      body: { level: "comment", label: "dee@example.org", lifetime: "month" },
    });
    expect(screen.queryByRole("dialog", { name: "Invite a guest" })).not.toBeInTheDocument();

    // The link is kept nowhere: not in the cache, and not after its dialog is closed.
    const cached = JSON.stringify(
      queryClient
        .getQueryCache()
        .getAll()
        .map(({ state }) => state.data),
    );
    const sent = JSON.stringify(
      queryClient
        .getMutationCache()
        .getAll()
        .map(({ state }) => [state.data, state.variables]),
    );
    expect(cached + sent).not.toContain(secret);
    await user.click(within(shown).getByRole("button", { name: "I have copied it" }));
    await waitFor(() => expect(screen.queryByDisplayValue(url)).not.toBeInTheDocument());
    expect(
      await within(dialog).findByRole("list", { name: "Guest invites nobody has used yet" }),
    ).toHaveTextContent("dee@example.org");
  });
});

describe("the guest invites of a page", () => {
  const pending = aGuestInvite();
  const ranOut = aGuestInvite({
    id: testId("InviteId", 2),
    label: "",
    expires_at: daysFromNow(-2),
    status: { status: "expired" },
  });
  const used = aGuestInvite({
    id: testId("InviteId", 3),
    label: "Gus",
    status: {
      status: "accepted",
      at: daysFromNow(-1),
      by: { user_id: testId("UserId", 4), display_name: "Gus" },
    },
  });

  const list = (dialog: HTMLElement) =>
    within(dialog).findByRole("list", { name: "Guest invites nobody has used yet" });

  it("lists the ones nobody has used, with what they give and until when", async () => {
    serve([pending, ranOut, used]);
    const { dialog } = await open();
    const items = within(await list(dialog)).getAllByRole("listitem");
    expect(items).toHaveLength(2);
    expect(items[0]).toHaveTextContent("dee@example.org");
    expect(items[0]).toHaveTextContent(/Can comment · works until/);
    expect(items[1]).toHaveTextContent("No note");
    expect(items[1]).toHaveTextContent(/ran out on/);
  });

  it("shows no list when there is no such invite", async () => {
    serve([used]);
    const { dialog } = await open();
    await waitFor(() => expect(within(dialog).getAllByRole("list")).toHaveLength(1));
  });

  it("makes a new link after a confirmation, and shows it once", async () => {
    const { api } = serve([pending], {
      [`POST ${P}/guest-invites/{invite_id}/link`]: () => ({
        url,
        expires_at: pending.expires_at,
      }),
    });
    const { user, dialog } = await open();
    await user.click(
      within(await list(dialog)).getByRole("button", { name: "Actions for “dee@example.org”" }),
    );
    await user.click(await screen.findByRole("menuitem", { name: "Make a new link…" }));
    const confirm = await screen.findByRole("alertdialog");
    expect(confirm).toHaveTextContent("The link you gave out before stops working at once.");
    await user.click(within(confirm).getByRole("button", { name: "Make new link" }));

    expect(await screen.findByRole("textbox", { name: "Invite link" })).toHaveValue(url);
    expect(api.calls(`POST ${P}/guest-invites/{invite_id}/link`)[0]).toMatchObject({
      path: { workspace_id, page_id, invite_id },
      body: null,
    });
  });

  it("revokes after a confirmation, and drops the line once the server has", async () => {
    const { api, setInvites } = serve([pending], {
      [`DELETE ${P}/guest-invites/{invite_id}`]: () => {
        setInvites([]);
        return null;
      },
    });
    const { user, dialog } = await open();
    await user.click(
      within(await list(dialog)).getByRole("button", { name: "Actions for “dee@example.org”" }),
    );
    await user.click(await screen.findByRole("menuitem", { name: "Revoke…" }));
    expect(api.calls(`DELETE ${P}/guest-invites/{invite_id}`)).toHaveLength(0);
    const confirm = await screen.findByRole("alertdialog", {
      name: "Revoke the invite “dee@example.org”?",
    });
    await user.click(within(confirm).getByRole("button", { name: "Revoke invite" }));

    await waitFor(() =>
      expect(
        within(dialog).queryByRole("list", { name: "Guest invites nobody has used yet" }),
      ).not.toBeInTheDocument(),
    );
    expect(api.calls(`DELETE ${P}/guest-invites/{invite_id}`)[0]?.path).toEqual({
      workspace_id,
      page_id,
      invite_id,
    });
  });

  it("says that the invite was accepted in the meantime instead of revoking it", async () => {
    serve([pending], { [`DELETE ${P}/guest-invites/{invite_id}`]: () => apiFailure("conflict") });
    const { user, dialog } = await open();
    await user.click(
      within(await list(dialog)).getByRole("button", { name: "Actions for “dee@example.org”" }),
    );
    await user.click(await screen.findByRole("menuitem", { name: "Revoke…" }));
    await user.click(await screen.findByRole("button", { name: "Revoke invite" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The invite “dee@example.org” was not ended. This invite was accepted in the meantime, so there is nothing left to end. The guest is on the list of who can open the page: remove them there.",
    );
  });

  it("says that the invite was used in the meantime instead of making a link", async () => {
    serve([pending], {
      [`POST ${P}/guest-invites/{invite_id}/link`]: () => apiFailure("conflict"),
    });
    const { user, dialog } = await open();
    await user.click(
      within(await list(dialog)).getByRole("button", { name: "Actions for “dee@example.org”" }),
    );
    await user.click(await screen.findByRole("menuitem", { name: "Make a new link…" }));
    await user.click(await screen.findByRole("button", { name: "Make new link" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "This invite was accepted or has run out in the meantime. Make a new invite instead.",
    );
  });

  it("says that the invites could not be loaded", async () => {
    serve([], { [`GET ${P}/guest-invites`]: () => apiFailure("unavailable") });
    const { dialog } = await open();
    expect(
      await within(dialog).findByText(/Could not load the guest invites of this page\./),
    ).toBeInTheDocument();
  });
});
