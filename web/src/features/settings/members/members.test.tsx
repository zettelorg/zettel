import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { Member } from "@/api/types";
import { writeStored } from "@/lib/storage";
import { apiFailure } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { renderApp } from "@/test/render-app";
import { passwordOnly } from "@/test/sign-in";

import { aMember, family, queryToast } from "../test-data";
import {
  ana,
  askToRemove,
  ben,
  optionsFor,
  path,
  pick,
  row,
  serve,
  W,
  workspace_id,
} from "./members-setup";

describe("the list of members", () => {
  it("shows everyone with their address and role, and marks the viewer", async () => {
    serve("member");
    renderApp(path);
    const table = await screen.findByRole("table", { name: "Members of Family" });
    expect(within(table).getAllByRole("row")).toHaveLength(5);
    expect(within(await row("Ana")).getByText("You")).toBeInTheDocument();
    expect(within(await row("Ben")).getByText("ben@example.org")).toBeInTheDocument();
    expect(within(await row("Ben")).getByText("Admin")).toBeInTheDocument();
    expect(within(await row("Gus")).getByText("Guest")).toBeInTheDocument();
  });

  it("is read-only for a member, and asks nothing about sign-in providers", async () => {
    // Ana's own browser: one that belongs to nobody asks on its way in, whatever it opens.
    writeStored("person", ana);
    const { api } = serve("member");
    renderApp(path);
    await row("Ben");
    expect(screen.queryByRole("combobox")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Actions for/ })).not.toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "Invite people" })).not.toBeInTheDocument();
    expect(api.calls("GET /api/auth/methods")).toEqual([]);
  });

  it("becomes 'not found' when the workspace is gone", async () => {
    serve("member", { [`GET ${W}/members`]: () => apiFailure("not_found") });
    renderApp(path);
    expect(await screen.findByRole("heading", { name: "Not found" })).toBeInTheDocument();
  });

  it("leads an admin to the invites", async () => {
    serve("admin");
    renderApp(path);
    expect(await screen.findByRole("link", { name: "Invite people" })).toHaveAttribute(
      "href",
      "/w/family/settings/invites",
    );
  });
});

describe("the roles on offer", () => {
  it("are all four for an owner, for anyone", async () => {
    const user = userEvent.setup();
    serve("owner");
    renderApp(path);
    expect(await optionsFor(user, "Ben")).toEqual(["Guest", "Member", "Admin", "Owner"]);
    expect(await optionsFor(user, "Gus")).toEqual(["Guest", "Member", "Admin", "Owner"]);
  });

  it("stop below owner for an admin, who cannot touch an owner at all", async () => {
    const user = userEvent.setup();
    const { change } = serve("admin");
    change([...family]);
    renderApp(path);
    expect(await optionsFor(user, "Cy")).toEqual(["Guest", "Member", "Admin"]);
    const owner = await row("Ana");
    expect(within(owner).queryByRole("combobox")).not.toBeInTheDocument();
    expect(within(owner).getByText("Owner")).toBeInTheDocument();
    expect(within(owner).queryByRole("button", { name: /^Actions for/ })).not.toBeInTheDocument();
  });
});

describe("a workspace whose owners cannot sign in", () => {
  const locked = family.map((member): Member =>
    member.role === "owner" ? { ...member, account: "disabled" } : member,
  );

  it("lets an admin make someone an owner, and says why", async () => {
    const user = userEvent.setup();
    const { api, change, give } = serve("admin", {
      [`PATCH ${W}/members/{user_id}`]: ({ path: { user_id }, body }) => give(user_id, body.role),
    });
    change([
      aMember({ role: "admin" }),
      ...locked.slice(1),
      aMember({
        user_id: testId("UserId", 9),
        display_name: "Olga",
        email: "olga@example.org",
        account: "disabled",
      }),
    ]);
    renderApp(path);

    expect(await screen.findByRole("note")).toHaveTextContent(
      "No owner of Family can sign in: their accounts are disabled. Until one can, you may make someone else an owner",
    );
    expect(within(await row("Olga")).getByText("Account disabled")).toBeInTheDocument();
    expect(within(await row("Olga")).queryByRole("combobox")).not.toBeInTheDocument();
    expect(await optionsFor(user, "Cy")).toEqual(["Guest", "Member", "Admin", "Owner"]);

    await pick(user, "Cy", "Owner");
    await waitFor(() =>
      expect(api.calls(`PATCH ${W}/members/{user_id}`)[0]?.body).toEqual({ role: "owner" }),
    );
    // With an owner who can sign in, the exception is over.
    await waitFor(() => expect(screen.queryByRole("note")).not.toBeInTheDocument());
    expect(within(await row("Ben")).getByRole("combobox")).toBeInTheDocument();
    expect(within(await row("Cy")).queryByRole("combobox")).not.toBeInTheDocument();
  });

  it("does not offer it while one owner can", async () => {
    const user = userEvent.setup();
    const { change } = serve("admin");
    change([
      aMember({ role: "admin" }),
      ...family.slice(1),
      aMember({
        user_id: testId("UserId", 9),
        display_name: "Olga",
        email: "olga@example.org",
      }),
    ]);
    renderApp(path);
    expect(await optionsFor(user, "Cy")).toEqual(["Guest", "Member", "Admin"]);
    expect(screen.queryByRole("note")).not.toBeInTheDocument();
  });
});

describe("removing someone", () => {
  it("asks first, says what is lost, waits for the server and reloads the list", async () => {
    const user = userEvent.setup();
    const { api, change } = serve("admin", {
      [`DELETE ${W}/members/{user_id}`]: () => {
        change(family.filter((member) => member.user_id !== ben));
        return null;
      },
    });
    renderApp(path);

    const dialog = await askToRemove(user, "Ben");
    expect(dialog).toHaveTextContent(
      "They lose access to every page in Family at once, and invite links they made stop working.",
    );
    expect(dialog).not.toHaveTextContent("group");
    expect(api.calls(`DELETE ${W}/members/{user_id}`)).toEqual([]);

    await user.click(within(dialog).getByRole("button", { name: "Remove from workspace" }));

    await waitFor(() =>
      expect(screen.queryByRole("row", { name: /^Ben/ })).not.toBeInTheDocument(),
    );
    expect(api.calls(`DELETE ${W}/members/{user_id}`)).toEqual([
      { path: { workspace_id, user_id: ben }, query: {}, body: null },
    ]);
  });

  it("gives the focus to the row that moved up when the one that had it is gone", async () => {
    const user = userEvent.setup();
    const { change } = serve("admin", {
      [`DELETE ${W}/members/{user_id}`]: () => {
        change(family.filter((member) => member.user_id !== ben));
        return null;
      },
    });
    renderApp(path);

    const dialog = await askToRemove(user, "Ben");
    await user.click(within(dialog).getByRole("button", { name: "Remove from workspace" }));

    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    // Cy's row stands where Ben's was. A long list stays where it is.
    await waitFor(() => expect(screen.getByRole("combobox", { name: "Role of Cy" })).toHaveFocus());
  });

  it("says that a group at the sign-in provider may bring them back, when there is one", async () => {
    const user = userEvent.setup();
    serve("admin", {
      "GET /api/auth/methods": () => ({
        ...passwordOnly(),
        providers: [{ key: "oidc", name: "authentik", sign_out_url: null }],
      }),
    });
    renderApp(path);

    expect(await askToRemove(user, "Ben")).toHaveTextContent(
      "If a group at authentik adds them here, take them out of that group first, or they are back within minutes, or at their next sign-in.",
    );
  });

  it("says nothing about a provider when the server cannot say whether there is one", async () => {
    const user = userEvent.setup();
    serve("admin", { "GET /api/auth/methods": () => apiFailure("unavailable") });
    renderApp(path);
    expect(await askToRemove(user, "Ben")).not.toHaveTextContent("group");
  });

  it("is not offered for the viewer, who leaves on the General page", async () => {
    serve("owner");
    renderApp(path);
    await row("Ben");
    expect(screen.queryByRole("button", { name: "Actions for Ana" })).not.toBeInTheDocument();
  });

  it.each([
    ["last_owner", "Ben is the only owner of Family. Make someone else an owner first."],
    ["not_found", "Ben is no longer a member: someone has removed them in the meantime."],
  ] as const)(
    "explains %s in the dialog, which stays, and reloads the list",
    async (code, text) => {
      const user = userEvent.setup();
      const { api, change } = serve("owner", {
        [`DELETE ${W}/members/{user_id}`]: () => {
          // Gone means gone: the list that is asked for next is without Ben.
          if (code === "not_found") change(family.filter((member) => member.user_id !== ben));
          return apiFailure(code);
        },
      });
      renderApp(path);

      const dialog = await askToRemove(user, "Ben");
      await user.click(within(dialog).getByRole("button", { name: "Remove from workspace" }));

      // Said with his name, which the dialog keeps although his row may be gone.
      expect(await within(dialog).findByRole("alert")).toHaveTextContent(
        `Ben was not removed. ${text}`,
      );
      expect(queryToast(`Mocked ${code}`)).not.toBeInTheDocument();
      expect(api.calls(`GET ${W}/members`)).toHaveLength(2);
    },
  );

  it("says what it has no words of its own for in the server's, in the dialog", async () => {
    const user = userEvent.setup();
    serve("owner", { [`DELETE ${W}/members/{user_id}`]: () => apiFailure("unavailable") });
    renderApp(path);

    const dialog = await askToRemove(user, "Ben");
    await user.click(within(dialog).getByRole("button", { name: "Remove from workspace" }));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "We don't know if Ben was removed. The server did not say. What is shown here was asked for again: check it before you do anything else.",
    );
    expect(queryToast("Something went wrong on the server. Try again.")).not.toBeInTheDocument();
  });
});
