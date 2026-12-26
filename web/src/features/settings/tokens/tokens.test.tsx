import { screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { ApiToken, WorkspaceRole } from "@/api/types";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";
import { daysFromNow, testId } from "@/test/ids";
import { renderApp } from "@/test/render-app";

import { formatDate } from "../shared/time";
import { anaAs, aToken, queryToast, remembered } from "../test-data";

const W = "/api/workspaces/{workspace_id}";
const path = "/w/family/settings/tokens";
const workspace_id = testId("WorkspaceId", 1);
const secret = `ztl_pat_${"cd".repeat(32)}12345678`;

const backup = aToken();
const unused = aToken({
  id: testId("ApiTokenId", 2),
  name: "Importer",
  scope: "write",
  last_four: "9f0c",
  last_used_at: null,
});
const old = aToken({
  id: testId("ApiTokenId", 3),
  name: "Old sync",
  scope: "admin",
  expires_at: daysFromNow(-3),
});

function serve(role: WorkspaceRole, more: MockHandlers = {}) {
  let tokens: ApiToken[] = [backup, unused, old];
  const api = mockApi({
    "GET /api/session": () => anaAs(role),
    [`GET ${W}/tokens`]: () => tokens,
    ...more,
  });
  return {
    api,
    change: (next: ApiToken[]) => {
      tokens = next;
    },
  };
}

const row = (name: string) => screen.findByRole("row", { name: new RegExp(`^${name}`) });

async function openForm(user: UserEvent) {
  await user.click(await screen.findByRole("button", { name: "New token" }));
  return screen.findByRole("dialog", { name: "New token" });
}

async function scopesOffered(user: UserEvent, form: HTMLElement) {
  await user.click(within(form).getByRole("combobox", { name: "What it may do" }));
  const options = within(await screen.findByRole("listbox")).getAllByRole("option");
  await user.keyboard("{Escape}");
  return options.map((option) => option.textContent);
}

describe("the list of tokens", () => {
  it("tells tokens apart by name, ending and scope, and says when each was used and ends", async () => {
    serve("member");
    renderApp(path);
    const table = await screen.findByRole("table", { name: "Your API tokens for Family" });
    expect(within(table).getAllByRole("row")).toHaveLength(4);

    const first = await row("Backup script");
    expect(first).toHaveTextContent("ends in a1b2");
    expect(first).toHaveTextContent("Read only");
    expect(first).toHaveTextContent("yesterday");
    expect(first).toHaveTextContent(formatDate(backup.expires_at));
    expect(within(first).queryByText(/^Ends/)).not.toBeInTheDocument();

    expect(await row("Importer")).toHaveTextContent("Never");
    expect(within(await row("Old sync")).getByText("Expired")).toBeInTheDocument();
  });

  it("warns about a token that ends within a week", async () => {
    const { change } = serve("member");
    change([
      aToken({ expires_at: daysFromNow(2) }),
      aToken({ ...unused, expires_at: daysFromNow(8) }),
    ]);
    renderApp(path);
    expect(within(await row("Backup script")).getByText("Ends in 2 days")).toBeInTheDocument();
    expect(within(await row("Importer")).queryByText(/^Ends/)).not.toBeInTheDocument();
  });

  it("lets a guest see and revoke their tokens, but not make one", async () => {
    serve("guest");
    renderApp(path);
    expect(
      within(await row("Backup script")).getByRole("button", { name: "Revoke Backup script" }),
    ).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "New token" })).not.toBeInTheDocument();
    expect(screen.getByText(/Guests cannot make tokens/)).toBeInTheDocument();
  });

  it("says what a token is for when there is none", async () => {
    const { change } = serve("member");
    change([]);
    renderApp(path);
    expect(await screen.findByText("No tokens yet")).toBeInTheDocument();
  });
});

describe("a new token", () => {
  it("offers the admin scope to admins and owners only", async () => {
    const user = userEvent.setup();
    serve("member");
    const member = renderApp(path);
    expect(await scopesOffered(user, await openForm(user))).toEqual([
      "Read only",
      "Read and write",
    ]);
    member.unmount();

    serve("admin");
    renderApp(path);
    expect(await scopesOffered(user, await openForm(user))).toEqual([
      "Read only",
      "Read and write",
      "Read, write and administer",
    ]);
  });

  it("explains the scope that is chosen", async () => {
    const user = userEvent.setup();
    serve("admin");
    renderApp(path);
    const form = await openForm(user);
    expect(form).toHaveTextContent("Reads what you can read in Family. Changes nothing.");
    await user.click(within(form).getByRole("combobox", { name: "What it may do" }));
    await user.click(await screen.findByRole("option", { name: "Read, write and administer" }));
    expect(form).toHaveTextContent(
      "Also does what only admins may: members, groups, the workspace's name and the audit log.",
    );
  });

  it("sends exactly what was chosen, and shows the secret once", async () => {
    const user = userEvent.setup();
    const made = aToken({ id: testId("ApiTokenId", 9), name: "Sync", scope: "write" });
    const { api, change } = serve("member", {
      [`POST ${W}/tokens`]: () => {
        change([made, backup]);
        return { token: made, secret };
      },
    });
    const { queryClient } = renderApp(path);

    const form = await openForm(user);
    const create = within(form).getByRole("button", { name: "Create token" });
    expect(create).toBeDisabled();
    await user.type(within(form).getByLabelText("Name"), "Sync");
    await user.click(within(form).getByRole("combobox", { name: "What it may do" }));
    await user.click(await screen.findByRole("option", { name: "Read and write" }));
    await user.click(within(form).getByRole("combobox", { name: "It works for" }));
    await user.click(await screen.findByRole("option", { name: "1 year" }));
    await user.click(create);

    const shown = await screen.findByRole("dialog", { name: "Copy your new token" });
    expect(within(shown).getByLabelText("Token")).toHaveValue(secret);
    expect(shown).toHaveTextContent("This token is shown only this once.");
    expect(api.calls(`POST ${W}/tokens`)).toEqual([
      {
        path: { workspace_id },
        query: {},
        body: { name: "Sync", scope: "write", lifetime: "year" },
      },
    ]);
    expect(remembered(queryClient)).not.toContain(secret);

    await user.click(within(shown).getByRole("button", { name: "I have copied it" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(document.body.innerHTML).not.toContain(secret);
    expect(await row("Sync")).toBeInTheDocument();
  });

  it("takes the form away the moment the secret is there, not when the list is back", async () => {
    const user = userEvent.setup();
    let asked = 0;
    serve("member", {
      [`POST ${W}/tokens`]: () => ({ token: backup, secret }),
      [`GET ${W}/tokens`]: () => {
        asked += 1;
        return asked === 1 ? [backup] : new Promise(() => undefined);
      },
    });
    renderApp(path);

    const form = await openForm(user);
    await user.type(within(form).getByLabelText("Name"), "Sync");
    await user.click(within(form).getByRole("button", { name: "Create token" }));

    expect(await screen.findByRole("dialog", { name: "Copy your new token" })).toBeInTheDocument();
    expect(screen.queryByRole("dialog", { name: "New token", hidden: true })).toBeNull();
  });

  it("says what to do when the role no longer allows the scope", async () => {
    const user = userEvent.setup();
    const { api } = serve("admin", { [`POST ${W}/tokens`]: () => apiFailure("forbidden") });
    renderApp(path);

    const form = await openForm(user);
    await user.type(within(form).getByLabelText("Name"), "Sync");
    await user.click(within(form).getByRole("button", { name: "Create token" }));

    expect(await within(form).findByRole("alert")).toHaveTextContent(
      "Your role in Family does not allow a token that may do this. Choose a narrower one.",
    );
    expect(queryToast("Mocked forbidden")).not.toBeInTheDocument();
    // The role has changed, so the session is asked who the viewer is now.
    await waitFor(() => expect(api.calls("GET /api/session").length).toBeGreaterThan(1));
  });
});

describe("revoking a token that is gone", () => {
  it("says so, without a toast, and shows the list as it is", async () => {
    const user = userEvent.setup();
    const { api, change } = serve("member", {
      [`DELETE ${W}/tokens/{token_id}`]: () => {
        change([unused, old]);
        return apiFailure("not_found");
      },
    });
    renderApp(path);

    await user.click(await screen.findByRole("button", { name: "Revoke Backup script" }));
    const dialog = await screen.findByRole("alertdialog");
    await user.click(within(dialog).getByRole("button", { name: "Revoke token" }));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "This token is gone already.",
    );
    expect(queryToast("Mocked not_found")).not.toBeInTheDocument();
    expect(api.calls(`GET ${W}/tokens`)).toHaveLength(2);
  });
});

describe("revoking a token", () => {
  it("asks first, and takes it off the list once the server has", async () => {
    const user = userEvent.setup();
    const { api, change } = serve("guest", {
      [`DELETE ${W}/tokens/{token_id}`]: () => {
        change([unused, old]);
        return null;
      },
    });
    renderApp(path);

    await user.click(await screen.findByRole("button", { name: "Revoke Backup script" }));
    const dialog = await screen.findByRole("alertdialog", { name: "Revoke “Backup script”?" });
    expect(dialog).toHaveTextContent(
      "Programs that use it stop working at once. This cannot be undone",
    );
    expect(api.calls(`DELETE ${W}/tokens/{token_id}`)).toEqual([]);
    await user.click(within(dialog).getByRole("button", { name: "Revoke token" }));

    await waitFor(() =>
      expect(screen.queryByRole("row", { name: /^Backup script/ })).not.toBeInTheDocument(),
    );
    expect(api.calls(`DELETE ${W}/tokens/{token_id}`)).toEqual([
      { path: { workspace_id, token_id: backup.id }, query: {}, body: null },
    ]);
  });
});
