import { screen, waitFor, within } from "@testing-library/react";
import userEvent, { type UserEvent } from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { PageSharing } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { deferred } from "@/test/deferred";

import { ShareButton } from "./ShareButton";
import {
  anEntry,
  ben,
  cy,
  design,
  general,
  gus,
  inherited,
  P,
  page_id,
  renderInWorkspace,
  restricted,
  serveSharing,
  workspace_id,
} from "./testing";

async function open() {
  const user = userEvent.setup();
  renderInWorkspace(
    <ShareButton page={page_id} isPublic={false} onReachChange={() => undefined} />,
  );
  await user.click(await screen.findByRole("button", { name: "Share" }));
  const dialog = await screen.findByRole("dialog", { name: "Share “Plan”" });
  await within(dialog).findByRole("list", { name: "Who can open this page" });
  return { user, dialog };
}

async function choose(user: UserEvent, name: string, option: string) {
  await user.click(await screen.findByRole("combobox", { name: `Access for ${name}` }));
  await user.click(await screen.findByRole("option", { name: option }));
}

const benAt = (level: "view" | "comment" | "edit" | "full"): PageSharing => ({
  mine: restricted.mine,
  mode: "restricted",
  entries: restricted.entries.map((entry) =>
    entry.name === "Ben" ? anEntry(entry.grantee, "Ben", { level, direct: level }) : entry,
  ),
});

const path = { workspace_id, page_id };

describe("changing a level", () => {
  it("sends exactly the grantee and the level, and shows what the server then says", async () => {
    const { api, change } = serveSharing(restricted, {
      [`PUT ${P}/access`]: () => {
        change(benAt("edit"));
        return null;
      },
    });
    const { user } = await open();
    await choose(user, "Ben", "Can edit");

    await waitFor(() => expect(api.calls(`PUT ${P}/access`)).toHaveLength(1));
    expect(api.calls(`PUT ${P}/access`)[0]).toMatchObject({
      path,
      body: { grantee: { kind: "user", user_id: ben }, change: { change: "set", level: "edit" } },
    });
    await waitFor(() =>
      expect(screen.getByRole("combobox", { name: "Access for Ben" })).toHaveTextContent(
        "Can edit",
      ),
    );
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("is busy until the server has answered, takes no second change, and keeps the focus", async () => {
    const answer = deferred();
    const { api } = serveSharing(restricted, {
      [`PUT ${P}/access`]: async () => {
        await answer.promise;
        return null;
      },
    });
    const { user } = await open();
    await choose(user, "Gus", "Can comment");

    expect(await screen.findByRole("status", { name: "Saving the change to Gus" })).toBeVisible();
    const trigger = screen.getByRole("combobox", { name: "Access for Gus" });
    // Not disabled: a disabled control drops the focus of somebody who chose by keyboard.
    expect(trigger).toBeEnabled();
    expect(trigger).toHaveFocus();
    await choose(user, "Gus", "Can edit");
    expect(api.calls(`PUT ${P}/access`)).toHaveLength(1);
    answer.resolve();
    await waitFor(() =>
      expect(
        screen.queryByRole("status", { name: "Saving the change to Gus" }),
      ).not.toBeInTheDocument(),
    );
  });

  it("puts the old level back when the server refuses, and says why", async () => {
    serveSharing(restricted, {
      [`PUT ${P}/access`]: () => apiFailure("forbidden", { message: "full access is needed" }),
    });
    const { user } = await open();
    await choose(user, "Ben", "Full access");

    expect(
      await screen.findByText("Access for Ben was not changed. Full access is needed"),
    ).toBeInTheDocument();
    expect(screen.getByRole("combobox", { name: "Access for Ben" })).toHaveTextContent(
      "Can comment",
    );
  });

  it("removes somebody with a body that says so", async () => {
    const { api, change } = serveSharing(restricted, {
      [`PUT ${P}/access`]: () => {
        change({
          mode: "restricted",
          entries: restricted.entries.filter(({ name }) => name !== "Design"),
        });
        return null;
      },
    });
    const { user } = await open();
    await choose(user, "Design", "Remove from this page");

    await waitFor(() =>
      expect(screen.queryByRole("combobox", { name: "Access for Design" })).not.toBeInTheDocument(),
    );
    expect(api.calls(`PUT ${P}/access`)[0]?.body).toEqual({
      grantee: { kind: "group", group_id: design },
      change: { change: "remove" },
    });
  });

  it("runs two changes at the same time", async () => {
    const answer = deferred();
    const { api } = serveSharing(restricted, {
      [`PUT ${P}/access`]: async () => {
        await answer.promise;
        return null;
      },
    });
    const { user } = await open();
    await choose(user, "Ben", "Can edit");
    await choose(user, "Gus", "Can edit");
    await waitFor(() => expect(api.calls(`PUT ${P}/access`)).toHaveLength(2));
    answer.resolve();
  });
});

describe("a refusal that the dialog explains itself", () => {
  it("says inline that somebody has to keep full access, without a toast", async () => {
    serveSharing(restricted, { [`PUT ${P}/access`]: () => apiFailure("last_full_access") });
    const { user } = await open();
    await choose(user, "Gus", "Remove from this page");

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(
      "Access for Gus was not changed. Somebody has to keep full access to this page. Give full access to someone else first.",
    );
    expect(screen.queryByText("mocked last_full_access")).not.toBeInTheDocument();
    expect(screen.getAllByRole("alert")).toHaveLength(1);
  });

  it("explains that a page cannot give less than it inherits, and offers to restrict it", async () => {
    const extended: PageSharing = {
      mine: restricted.mine,
      mode: "extended",
      entries: [
        ...inherited.entries,
        anEntry({ kind: "user", user_id: ben }, "Ben", { level: "full", direct: "full" }),
      ],
    };
    serveSharing(extended, { [`PUT ${P}/access`]: () => apiFailure("inherited_access_is_wider") });
    const { user } = await open();
    await choose(user, "Ben", "Can view");

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(/a page cannot give less than it inherits/);
    await user.click(within(alert).getByRole("button", { name: "Restrict this page" }));
    expect(
      await screen.findByRole("group", {
        name: "Who keeps access when this page stops inheriting?",
      }),
    ).toBeInTheDocument();
  });

  it("says that a guest cannot have full access", async () => {
    serveSharing(restricted, { [`PUT ${P}/access`]: () => apiFailure("conflict") });
    const { user } = await open();
    await choose(user, "Ben", "Full access");
    expect(await screen.findByRole("alert")).toHaveTextContent("A guest cannot have full access.");
  });

  it("shows that the page is gone once the server says so", async () => {
    let gone = false;
    serveSharing(restricted, {
      [`PUT ${P}/access`]: () => {
        gone = true;
        return null;
      },
      [`GET ${P}/access`]: () => (gone ? apiFailure("not_found") : restricted),
    });
    const { user, dialog } = await open();
    await choose(user, "Ben", "Can view");

    expect(
      await within(dialog).findByText("This page was deleted, or it is no longer shared with you."),
    ).toBeInTheDocument();
    expect(within(dialog).queryByRole("list")).not.toBeInTheDocument();
    expect(within(dialog).queryByRole("switch")).not.toBeInTheDocument();
  });
});

describe("adding somebody", () => {
  const withCy: PageSharing = {
    mine: restricted.mine,
    mode: "restricted",
    entries: [...restricted.entries, anEntry({ kind: "user", user_id: cy }, "Cy")],
  };

  it("finds a person by name and adds them with the chosen level", async () => {
    const { api, change } = serveSharing(restricted, {
      [`PUT ${P}/access`]: () => {
        change(withCy);
        return null;
      },
    });
    const { user, dialog } = await open();
    await user.click(within(dialog).getByRole("combobox", { name: "Access for whoever you add" }));
    await user.click(await screen.findByRole("option", { name: "Can edit" }));
    await user.type(within(dialog).getByRole("textbox", { name: "Add people or groups" }), "cy");
    await user.click(await within(dialog).findByRole("button", { name: "Add Cy" }));

    await waitFor(() =>
      expect(screen.getByRole("combobox", { name: "Access for Cy" })).toHaveTextContent("Can edit"),
    );
    expect(api.calls(`PUT ${P}/access`)[0]).toMatchObject({
      path,
      body: { grantee: { kind: "user", user_id: cy }, change: { change: "set", level: "edit" } },
    });
    expect(within(dialog).getByRole("textbox", { name: "Add people or groups" })).toHaveValue("");
  });

  it("does not list somebody before the server has added them", async () => {
    const answer = deferred();
    serveSharing(restricted, {
      [`PUT ${P}/access`]: async () => {
        await answer.promise;
        return null;
      },
    });
    const { user, dialog } = await open();
    await user.type(within(dialog).getByRole("textbox", { name: "Add people or groups" }), "cy");
    await user.click(await within(dialog).findByRole("button", { name: "Add Cy" }));

    expect(await within(dialog).findByText("Adding Cy…")).toBeInTheDocument();
    expect(screen.queryByRole("combobox", { name: "Access for Cy" })).not.toBeInTheDocument();
    answer.resolve();
  });

  it("says who was not added when the server refuses", async () => {
    serveSharing(restricted, { [`PUT ${P}/access`]: () => apiFailure("page_trashed") });
    const { user, dialog } = await open();
    await user.type(within(dialog).getByRole("textbox", { name: "Add people or groups" }), "cy");
    await user.click(await within(dialog).findByRole("button", { name: "Add Cy" }));
    expect(
      await within(dialog).findByText(/Cy was not added\. This page is in the trash\./),
    ).toBeInTheDocument();
    expect(screen.queryByRole("combobox", { name: "Access for Cy" })).not.toBeInTheDocument();
  });

  it("adds everyone in the workspace, and a group, by their grantee", async () => {
    const { api } = serveSharing(
      { mode: "restricted", entries: restricted.entries.slice(0, 3) },
      { [`PUT ${P}/access`]: () => null },
    );
    const { user, dialog } = await open();
    const field = within(dialog).getByRole("textbox", { name: "Add people or groups" });
    await user.type(field, "everyone");
    await user.click(await within(dialog).findByRole("button", { name: "Add Everyone in Family" }));
    // One click must not share with a whole workspace.
    expect(api.calls(`PUT ${P}/access`)).toHaveLength(0);
    const confirm = await screen.findByRole("alertdialog", {
      name: "Share this page with everyone in Family?",
    });
    expect(confirm).toHaveTextContent(
      "Every member, now and later, will be able to view this page and the pages under it. Guests are not included.",
    );
    await user.click(within(confirm).getByRole("button", { name: "Share with everyone" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    await user.type(field, "desi");
    await user.click(await within(dialog).findByRole("button", { name: "Add Design" }));

    await waitFor(() => expect(api.calls(`PUT ${P}/access`)).toHaveLength(2));
    expect(api.calls(`PUT ${P}/access`).map(({ body }) => body)).toEqual([
      { grantee: { kind: "everyone" }, change: { change: "set", level: "view" } },
      { grantee: { kind: "group", group_id: design }, change: { change: "set", level: "view" } },
    ]);
  });

  it("leaves out whoever this page gives access already, and keeps who only inherits", async () => {
    serveSharing({
      mode: "extended",
      entries: [
        ...inherited.entries,
        anEntry({ kind: "user", user_id: ben }, "Ben"),
        anEntry({ kind: "user", user_id: gus }, "Gus", {
          source: { from: "space", space_id: general, name: "General" },
          direct: null,
        }),
      ],
    });
    const { user, dialog } = await open();
    const field = within(dialog).getByRole("textbox", { name: "Add people or groups" });
    await user.type(field, "ben");
    expect(
      await within(dialog).findByText("Ben is on the list already. Change the level there."),
    ).toBeInTheDocument();
    await user.clear(field);
    await user.type(field, "gus");
    expect(await within(dialog).findByRole("button", { name: "Add Gus" })).toBeInTheDocument();
  });

  it("does not add a guest with full access", async () => {
    const { api } = serveSharing({ mode: "restricted", entries: restricted.entries.slice(0, 2) });
    const { user, dialog } = await open();
    await user.click(within(dialog).getByRole("combobox", { name: "Access for whoever you add" }));
    await user.click(await screen.findByRole("option", { name: "Full access" }));
    await user.type(within(dialog).getByRole("textbox", { name: "Add people or groups" }), "gus");
    const add = await within(dialog).findByRole("button", { name: "Add Gus" });
    expect(add).toHaveAttribute("aria-disabled", "true");
    expect(add).toHaveAccessibleDescription(
      "A guest cannot have full access. Choose another level.",
    );
    await user.click(add);
    expect(api.calls(`PUT ${P}/access`)).toHaveLength(0);
  });

  it("says that the members could not be loaded instead of finding nobody", async () => {
    serveSharing(
      { mode: "restricted", entries: restricted.entries.slice(0, 3) },
      { "GET /api/workspaces/{workspace_id}/members": () => apiFailure("unavailable") },
    );
    const { user, dialog } = await open();
    expect(
      await within(dialog).findByText(/Could not load the members, so they cannot be found here\./),
    ).toBeInTheDocument();
    await user.type(within(dialog).getByRole("textbox", { name: "Add people or groups" }), "desi");
    expect(await within(dialog).findByRole("button", { name: "Add Design" })).toBeInTheDocument();
  });
});
