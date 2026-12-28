import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { apiFailure } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { daysFromNow, testId } from "@/test/ids";
import { renderApp } from "@/test/render-app";

import { formatDate } from "../shared/time";
import { aToken, queryToast, remembered } from "../test-data";
import {
  backup,
  choose,
  chooseWhere,
  EVERYWHERE,
  old,
  openForm,
  path,
  row,
  scopesOffered,
  secret,
  serve,
  unused,
  W,
  workspace_id,
} from "./tokens-setup";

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
    const user = userEvent.setup();
    await choose(user, "Backup script", "Revoke…");
    expect(await screen.findByRole("alertdialog")).toBeInTheDocument();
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
      "Read, write, share and delete",
    ]);
    member.unmount();

    serve("admin");
    renderApp(path);
    expect(await scopesOffered(user, await openForm(user))).toEqual([
      "Read only",
      "Read and write",
      "Read, write, share and delete",
      "Everything, and administer",
    ]);
  });

  it("explains the scope that is chosen", async () => {
    const user = userEvent.setup();
    serve("admin");
    renderApp(path);
    const form = await openForm(user);
    expect(form).toHaveTextContent("Reads what you can read in Family. Changes nothing.");
    await user.click(within(form).getByRole("combobox", { name: "What it may do" }));
    await user.click(await screen.findByRole("option", { name: "Read and write" }));
    expect(form).toHaveTextContent(
      "Reads what you can read in Family. Also makes and changes pages with their files, tags and properties, and databases with their rows, comments on them, reads their older versions and puts one back, moves pages and puts them in the trash.",
    );
    await user.click(within(form).getByRole("combobox", { name: "What it may do" }));
    await user.click(await screen.findByRole("option", { name: "Read, write, share and delete" }));
    // What it adds, and to what.
    expect(form).toHaveTextContent(
      "Everything “Read and write” does. Also shares pages and spaces, moves pages to where other people can read them, makes a database of a page, deletes for good, and brings a deleted property back.",
    );
    expect(form).toHaveTextContent(
      "Give it to an AI assistant only for a single task, and with a short life.",
    );
    await user.click(within(form).getByRole("combobox", { name: "What it may do" }));
    await user.click(await screen.findByRole("option", { name: "Everything, and administer" }));
    expect(form).toHaveTextContent(
      "Everything “Read, write, share and delete” does. Also changes people's roles and who is in which group, makes spaces, renames the workspace, deletes tags, makes the search index anew, and reads the invites and the audit log.",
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
    // A name is not enough: where it may go has to be chosen.
    expect(create).toBeDisabled();
    await chooseWhere(user, form, EVERYWHERE);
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
        body: {
          name: "Sync",
          scope: "write",
          // Nobody ticked the box, so an AI assistant with this token only reads.
          reach: { kind: "workspace", mcp: "refused" },
          lifetime: "year",
        },
      },
    ]);
    expect(remembered(queryClient)).not.toContain(secret);

    await user.click(within(shown).getByRole("button", { name: "I have copied it" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(document.body.innerHTML).not.toContain(secret);
    expect(await row("Sync")).toBeInTheDocument();
  });

  it("takes back a token whose secret got lost on the way, and makes another", async () => {
    const user = userEvent.setup();
    const token_id = testId("ApiTokenId", 8);
    const answer = deferred();
    const answers = [
      // The browser has sent it twice, and only the second answer came.
      async () => {
        await answer.promise;
        return apiFailure("already_done", { made: { kind: "token", token_id } });
      },
      () => ({ token: backup, secret }),
    ];
    const { api } = serve("member", {
      [`POST ${W}/tokens`]: () => answers.shift()?.() ?? apiFailure("internal"),
      [`DELETE ${W}/tokens/{token_id}`]: () => null,
    });
    renderApp(path);
    const form = await openForm(user);
    await user.type(within(form).getByLabelText("Name"), "Sync");
    await chooseWhere(user, form, EVERYWHERE);
    const create = within(form).getByRole("button", { name: "Create token" });
    await user.click(create);
    await waitFor(() => expect(create).toHaveAttribute("aria-busy", "true"));
    answer.resolve();

    const said = await within(form).findByText(/^The token was made, but it got lost/);
    // It would not be true, and somebody would be left with a token they do not know of.
    expect(form).not.toHaveTextContent("was not made");
    expect(said).toHaveTextContent("Take it back and make another.");
    expect(api.calls(`DELETE ${W}/tokens/{token_id}`)).toHaveLength(0);
    await user.click(within(form).getByRole("button", { name: "Take it back and make another" }));

    const shown = await screen.findByRole("dialog", { name: "Copy your new token" });
    expect(within(shown).getByLabelText("Token")).toHaveValue(secret);
    expect(api.calls(`DELETE ${W}/tokens/{token_id}`)).toMatchObject([
      { path: { workspace_id, token_id } },
    ]);
    expect(api.calls(`POST ${W}/tokens`)).toHaveLength(2);
  });

  // A second token would be valid, and nobody would ever have seen it.
  it("makes one token when the form is sent twice before it is drawn again", async () => {
    const user = userEvent.setup();
    const { api } = serve("member", { [`POST ${W}/tokens`]: () => ({ token: backup, secret }) });
    renderApp(path);

    const dialog = await openForm(user);
    await user.type(within(dialog).getByLabelText("Name"), "Sync");
    await chooseWhere(user, dialog, EVERYWHERE);
    const form = dialog.querySelector("form");
    if (form === null) throw new Error("no form");
    fireEvent.submit(form);
    fireEvent.submit(form);

    await screen.findByRole("dialog", { name: "Copy your new token" });
    expect(api.calls(`POST ${W}/tokens`)).toHaveLength(1);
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
    await chooseWhere(user, form, EVERYWHERE);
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
    await chooseWhere(user, form, EVERYWHERE);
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

    await choose(user, "Backup script", "Revoke…");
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

    await choose(user, "Backup script", "Revoke…");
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
