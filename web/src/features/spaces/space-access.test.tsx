import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { AccessEntry, AccessLevel, Grantee } from "@/api/types";
import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { renderApp } from "@/test/render-app";
import { ana, ben, cy, workspace_id } from "@/test/sharing";

import { choose, general, ops, path, S, serveSpaces } from "./testing";

const line = (grantee: Grantee, name: string, level: AccessLevel): AccessEntry => ({
  grantee,
  name,
  level,
  source: { from: "here" },
  is_capped: false,
  direct: { level, without: null, mine_without: "full" },
});

const entries: AccessEntry[] = [
  line({ kind: "everyone" }, "Family", "edit"),
  line({ kind: "user", user_id: ana }, "Ana", "full"),
  line({ kind: "user", user_id: ben }, "Ben", "full"),
];

function serve(more: MockHandlers = {}) {
  let now = entries;
  const served = serveSpaces("owner", [general, ops], {
    // Ops is the space where Ana can only look.
    [`GET ${S}/access`]: ({ path: { space_id } }) => ({
      mine: { level: space_id === ops.id ? "view" : "full", source: { from: "everyone" } },
      entries: now,
    }),
    ...more,
  });
  return {
    ...served,
    setEntries: (next: AccessEntry[]) => {
      now = next;
    },
  };
}

async function open(name: string) {
  const user = userEvent.setup();
  renderApp(path);
  await choose(user, name, "Who can open it…");
  const dialog = await screen.findByRole("dialog", { name: `Who can open “${name}”` });
  await within(dialog).findByRole("list", { name: "Who can open this space" });
  return { user, dialog };
}

describe("who can open a space", () => {
  it("lists everyone on it with their level", async () => {
    serve();
    const { dialog } = await open("General");
    const items = within(dialog).getAllByRole("listitem");
    expect(items).toHaveLength(3);
    expect(items[0]).toHaveTextContent("Everyone in Family");
    expect(within(dialog).getByRole("combobox", { name: "Access for Ben" })).toHaveTextContent(
      "Full access",
    );
    expect(dialog).toHaveTextContent(
      "Whoever is listed here can open every page in this space, except pages that are restricted.",
    );
  });

  it("changes a level with exactly the grantee and the level", async () => {
    const { api, setEntries } = serve({
      [`PUT ${S}/access`]: () => {
        setEntries(
          entries.map((entry) =>
            entry.name === "Ben" ? line(entry.grantee, "Ben", "view") : entry,
          ),
        );
        return null;
      },
    });
    const { user, dialog } = await open("General");
    await user.click(within(dialog).getByRole("combobox", { name: "Access for Ben" }));
    await user.click(await screen.findByRole("option", { name: "Can view" }));

    await waitFor(() =>
      expect(within(dialog).getByRole("combobox", { name: "Access for Ben" })).toHaveTextContent(
        "Can view",
      ),
    );
    expect(api.calls(`PUT ${S}/access`)[0]).toMatchObject({
      path: { workspace_id, space_id: general.id },
      body: { grantee: { kind: "user", user_id: ben }, change: { change: "set", level: "view" } },
    });
  });

  it("removes somebody and adds somebody", async () => {
    const { api } = serve({ [`PUT ${S}/access`]: () => null });
    const { user, dialog } = await open("General");
    await user.click(
      within(dialog).getByRole("combobox", { name: "Access for Everyone in Family" }),
    );
    await user.click(await screen.findByRole("option", { name: "Remove from this space" }));
    // Everybody at once is asked about first.
    expect(api.calls(`PUT ${S}/access`)).toHaveLength(0);
    const confirm = await screen.findByRole("alertdialog", {
      name: "Remove everyone in Family from this space?",
    });
    expect(confirm).toHaveTextContent(
      "Members can then open this space only if they are on the list by name or through a group.",
    );
    await user.click(within(confirm).getByRole("button", { name: "Remove everyone" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    await user.type(within(dialog).getByRole("textbox", { name: "Add people or groups" }), "cy");
    await user.click(await within(dialog).findByRole("button", { name: "Add Cy" }));

    await waitFor(() => expect(api.calls(`PUT ${S}/access`)).toHaveLength(2));
    expect(api.calls(`PUT ${S}/access`).map(({ body }) => body)).toEqual([
      { grantee: { kind: "everyone" }, change: { change: "remove" } },
      { grantee: { kind: "user", user_id: cy }, change: { change: "set", level: "view" } },
    ]);
  });

  it("says inline that somebody has to keep full access", async () => {
    serve({ [`PUT ${S}/access`]: () => apiFailure("last_full_access") });
    const { user, dialog } = await open("General");
    await user.click(within(dialog).getByRole("combobox", { name: "Access for Ben" }));
    await user.click(await screen.findByRole("option", { name: "Can edit" }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "Access for Ben was not changed. Somebody has to keep full access to this space. Give full access to someone else first.",
    );
    expect(within(dialog).getByRole("combobox", { name: "Access for Ben" })).toHaveTextContent(
      "Full access",
    );
  });

  it("offers no guest invite: a guest is invited to a page", async () => {
    serve();
    const { user, dialog } = await open("General");
    await user.type(
      within(dialog).getByRole("textbox", { name: "Add people or groups" }),
      "dee@example.org",
    );
    expect(await within(dialog).findByText("Nobody here matches “dee@example.org”.")).toBeVisible();
    expect(within(dialog).queryByRole("button", { name: /as a guest/ })).not.toBeInTheDocument();
  });

  it("is read-only without full access to the space", async () => {
    serve();
    const { dialog } = await open("Ops");
    expect(within(dialog).queryByRole("combobox")).not.toBeInTheDocument();
    expect(within(dialog).queryByRole("textbox")).not.toBeInTheDocument();
    expect(dialog).toHaveTextContent(
      "Only people with full access to this space can change who can open it.",
    );
  });

  it("says that the list could not be loaded instead of showing an empty one", async () => {
    const user = userEvent.setup();
    serve({ [`GET ${S}/access`]: () => apiFailure("unavailable") });
    renderApp(path);
    await choose(user, "General", "Who can open it…");
    const dialog = await screen.findByRole("dialog", { name: "Who can open “General”" });
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      /Could not load who can open this space\./,
    );
    expect(within(dialog).queryByRole("list")).not.toBeInTheDocument();
    expect(within(dialog).queryByRole("textbox")).not.toBeInTheDocument();
  });
});
