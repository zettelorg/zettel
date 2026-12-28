import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { apiFailure } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { testId } from "@/test/ids";
import { renderApp } from "@/test/render-app";
import { aSpace, positions, workspace_id } from "@/test/sharing";

import {
  actionsOf,
  choose,
  designSpace,
  general,
  mine,
  ops,
  path,
  row,
  S,
  serveSpaces,
  W,
} from "./testing";

describe("the list of spaces", () => {
  it("shows each space with what it is and what the reader may do in it", async () => {
    serveSpaces("owner");
    renderApp(path);
    const table = await screen.findByRole("table", { name: "Spaces of Family" });
    expect(within(table).getAllByRole("row")).toHaveLength(5);
    expect(await row("General")).toHaveTextContent("Team space");
    expect(await row("General")).toHaveTextContent("Full access");
    expect(await row("Ops")).toHaveTextContent("Can view");
    expect(await row("Private")).toHaveTextContent("Your private space");
  });

  it("offers each space only what can be done with it", async () => {
    const user = userEvent.setup();
    serveSpaces("owner");
    renderApp(path);
    expect(await actionsOf(user, "General")).toEqual([
      "Who can open it…",
      "Rename…",
      "Change icon…",
      "Move down",
      "Export",
      "Delete…",
    ]);
    expect(await actionsOf(user, "Design")).toEqual([
      "Who can open it…",
      "Rename…",
      "Change icon…",
      "Move up",
      "Move down",
      "Export",
      "Delete…",
    ]);
    // Without full access there is nothing to change, only to read and to take along.
    expect(await actionsOf(user, "Ops")).toEqual(["Who can open it…", "Export"]);
    // A private space keeps its name, its one person and its place.
    expect(await actionsOf(user, "Private")).toEqual(["Change icon…", "Export"]);
  });

  it("exports a space as either content, by a link that the browser saves", async () => {
    const user = userEvent.setup();
    serveSpaces("member");
    renderApp(path);
    await user.click(
      within(await row("General")).getByRole("button", { name: "Actions for General" }),
    );
    await user.click(await screen.findByRole("menuitem", { name: "Export" }));
    const html = await screen.findByRole("menuitem", { name: "As HTML" });
    const export_ = `/api/workspaces/${workspace_id}/spaces/${general.id}/export`;
    expect(html).toHaveAttribute("href", `${export_}?format=html`);
    expect(html).toHaveAttribute("download");
    expect(screen.getByRole("menuitem", { name: "As Markdown" })).toHaveAttribute(
      "href",
      `${export_}?format=markdown`,
    );
  });

  it("offers to delete a private space that nobody owns any more, and no other", async () => {
    const user = userEvent.setup();
    const left = aSpace({
      id: testId("SpaceId", 7),
      kind: { kind: "private", owner: null },
      name: "Left behind",
    });
    serveSpaces("owner", [general, left, mine]);
    renderApp(path);
    expect(await row("Left behind")).toHaveTextContent(
      "A private space whose owner has left the workspace.",
    );
    expect(await actionsOf(user, "Left behind")).toEqual(["Change icon…", "Export", "Delete…"]);
    expect(await actionsOf(user, "Private")).toEqual(["Change icon…", "Export"]);
  });

  it("lets only admins make a space", async () => {
    serveSpaces("member");
    renderApp(path);
    await row("General");
    expect(screen.queryByRole("button", { name: "New space" })).not.toBeInTheDocument();
    expect(screen.getByText(/Admins of Family make new spaces\./)).toBeInTheDocument();
  });

  it("says that the spaces could not be loaded, and offers to try again", async () => {
    const user = userEvent.setup();
    let fail = true;
    serveSpaces("owner", [general], {
      [`GET ${W}/spaces`]: () => (fail ? apiFailure("unavailable") : [general]),
    });
    renderApp(path);
    expect(await screen.findByRole("alert")).toHaveTextContent(/Could not load the spaces\./);
    expect(screen.queryByText("No spaces")).not.toBeInTheDocument();
    fail = false;
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(await row("General")).toBeInTheDocument();
  });

  it("says what a space is when there is none to open", async () => {
    serveSpaces("guest", []);
    renderApp(path);
    expect(await screen.findByText("No spaces you can open")).toBeInTheDocument();
  });
});

describe("a new space", () => {
  const made = aSpace({ id: testId("SpaceId", 9), name: "Recipes", icon: "🍲" });

  async function fill(user: ReturnType<typeof userEvent.setup>, who: string | null) {
    await user.click(await screen.findByRole("button", { name: "New space" }));
    const form = await screen.findByRole("dialog", { name: "New space" });
    await user.type(within(form).getByLabelText("Name"), " Recipes ");
    await user.type(within(form).getByLabelText("Icon"), "🍲");
    if (who !== null) {
      await user.click(within(form).getByRole("combobox", { name: "Who can open it" }));
      await user.click(await screen.findByRole("option", { name: who }));
    }
    return form;
  }

  it.each([
    [null, "edit"],
    ["Everyone in Family can view", "view"],
    ["Only people I add", null],
  ] as const)("sends who can open it: %s", async (who, everyone) => {
    const user = userEvent.setup();
    const { api, change } = serveSpaces("admin", [general], {
      [`POST ${W}/spaces`]: () => {
        change([general, made]);
        return made;
      },
    });
    renderApp(path);
    const form = await fill(user, who);
    await user.click(within(form).getByRole("button", { name: "Create space" }));

    expect(await row("Recipes")).toBeInTheDocument();
    expect(api.calls(`POST ${W}/spaces`)[0]).toMatchObject({
      path: { workspace_id },
      body: { name: "Recipes", icon: "🍲", everyone },
    });
    expect(screen.queryByRole("dialog", { name: "New space" })).not.toBeInTheDocument();
  });

  it("offers the three ways to open it, in words", async () => {
    const user = userEvent.setup();
    serveSpaces("admin", [general]);
    renderApp(path);
    await user.click(await screen.findByRole("button", { name: "New space" }));
    const form = await screen.findByRole("dialog", { name: "New space" });
    await user.click(within(form).getByRole("combobox", { name: "Who can open it" }));
    expect((await screen.findAllByRole("option")).map((option) => option.textContent)).toEqual([
      "Everyone in Family can edit",
      "Everyone in Family can view",
      "Only people I add",
    ]);
  });

  it("sends no icon when none was given, and needs a name", async () => {
    const user = userEvent.setup();
    const { api } = serveSpaces("admin", [general], { [`POST ${W}/spaces`]: () => made });
    renderApp(path);
    await user.click(await screen.findByRole("button", { name: "New space" }));
    const form = await screen.findByRole("dialog", { name: "New space" });
    expect(within(form).getByRole("button", { name: "Create space" })).toBeDisabled();
    await user.type(within(form).getByLabelText("Name"), "Recipes");
    await user.click(within(form).getByRole("button", { name: "Create space" }));
    await waitFor(() => expect(api.calls(`POST ${W}/spaces`)).toHaveLength(1));
    expect(api.calls(`POST ${W}/spaces`)[0]?.body).toEqual({
      name: "Recipes",
      icon: null,
      everyone: "edit",
    });
  });

  it("keeps the form and says what is wrong with a field the server refuses", async () => {
    const user = userEvent.setup();
    serveSpaces("admin", [general], {
      [`POST ${W}/spaces`]: () =>
        apiFailure("bad_request", { field: "icon", message: "an icon is one emoji" }),
    });
    renderApp(path);
    const form = await fill(user, null);
    await user.click(within(form).getByRole("button", { name: "Create space" }));
    expect(await within(form).findByText("An icon is one emoji")).toBeInTheDocument();
    expect(within(form).getByLabelText("Name")).toHaveValue(" Recipes ");
  });
});

describe("changing a space", () => {
  it("renames with exactly the new name", async () => {
    const user = userEvent.setup();
    const renamed = { ...designSpace, name: "Studio" };
    const { api, change } = serveSpaces("owner", [general, designSpace], {
      [`PATCH ${S}`]: () => {
        change([general, renamed]);
        return renamed;
      },
    });
    renderApp(path);
    await choose(user, "Design", "Rename…");
    const form = await screen.findByRole("dialog", { name: "Rename “Design”" });
    const name = within(form).getByLabelText("Name");
    expect(name).toHaveValue("Design");
    await user.clear(name);
    await user.type(name, "Studio");
    await user.click(within(form).getByRole("button", { name: "Rename" }));

    expect(await row("Studio")).toBeInTheDocument();
    expect(api.calls(`PATCH ${S}`)[0]).toMatchObject({
      path: { workspace_id, space_id: designSpace.id },
      body: { edit: "rename", name: "Studio" },
    });
  });

  it("sets an icon, and clears it when the field is emptied", async () => {
    const user = userEvent.setup();
    const { api } = serveSpaces("owner", [general, designSpace], {
      [`PATCH ${S}`]: ({ path: { space_id } }) => (space_id === general.id ? general : designSpace),
    });
    renderApp(path);
    await choose(user, "General", "Change icon…");
    let form = await screen.findByRole("dialog", { name: "Icon of “General”" });
    await user.type(within(form).getByLabelText("Icon"), "🏠");
    await user.click(within(form).getByRole("button", { name: "Save icon" }));
    await waitFor(() => expect(api.calls(`PATCH ${S}`)).toHaveLength(1));
    expect(api.calls(`PATCH ${S}`)[0]?.body).toEqual({ edit: "set_icon", icon: "🏠" });
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());

    await choose(user, "Design", "Change icon…");
    form = await screen.findByRole("dialog", { name: "Icon of “Design”" });
    expect(within(form).getByLabelText("Icon")).toHaveValue("🎨");
    await user.clear(within(form).getByLabelText("Icon"));
    await user.click(within(form).getByRole("button", { name: "Save icon" }));
    await waitFor(() => expect(api.calls(`PATCH ${S}`)).toHaveLength(2));
    expect(api.calls(`PATCH ${S}`)[1]?.body).toEqual({ edit: "clear_icon" });
  });

  /** The spaces in the order of the table. */
  const names = () =>
    screen
      .getAllByRole("rowheader")
      .map((cell) => ["General", "Design", "Ops"].find((name) => within(cell).queryByText(name)));

  it("moves a space up at once, by the space it goes before", async () => {
    const user = userEvent.setup();
    const answer = deferred();
    const { api } = serveSpaces("owner", [general, designSpace, ops], {
      [`PATCH ${S}`]: async () => {
        await answer.promise;
        return { ...designSpace, position: positions[0] };
      },
    });
    renderApp(path);
    await choose(user, "Design", "Move up");

    await waitFor(() => expect(names()).toEqual(["Design", "General", "Ops"]));
    expect(api.calls(`PATCH ${S}`)[0]).toMatchObject({
      path: { workspace_id, space_id: designSpace.id },
      body: { edit: "reorder", order: { to: "before", space_id: general.id } },
    });
    answer.resolve();
  });

  it("moves a space down by the space it goes after", async () => {
    const user = userEvent.setup();
    const { api } = serveSpaces("owner", [general, designSpace, ops], {
      [`PATCH ${S}`]: () => general,
    });
    renderApp(path);
    await choose(user, "General", "Move down");
    await waitFor(() => expect(api.calls(`PATCH ${S}`)).toHaveLength(1));
    expect(api.calls(`PATCH ${S}`)[0]?.body).toEqual({
      edit: "reorder",
      order: { to: "after", space_id: designSpace.id },
    });
  });

  it("puts a space back and says so when the server refuses the move", async () => {
    const user = userEvent.setup();
    serveSpaces("owner", [general, designSpace, ops], {
      [`PATCH ${S}`]: () => apiFailure("forbidden", { message: "full access is needed" }),
    });
    renderApp(path);
    await choose(user, "Design", "Move up");
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "“Design” was not changed. Full access is needed",
    );
    await waitFor(() => expect(names()).toEqual(["General", "Design", "Ops"]));
  });

  it("deletes only after a confirmation that says what is lost", async () => {
    const user = userEvent.setup();
    const { api, change } = serveSpaces("owner", [general, designSpace], {
      [`DELETE ${S}`]: () => {
        change([general]);
        return null;
      },
    });
    renderApp(path);
    await choose(user, "Design", "Delete…");
    const confirm = await screen.findByRole("alertdialog", { name: "Delete the space “Design”?" });
    expect(confirm).toHaveTextContent("Only a space without pages can be deleted.");
    expect(api.calls(`DELETE ${S}`)).toHaveLength(0);
    await user.click(within(confirm).getByRole("button", { name: "Delete space" }));

    await waitFor(() => expect(screen.queryByRole("row", { name: /^Design/ })).toBeNull());
    expect(api.calls(`DELETE ${S}`)[0]?.path).toEqual({
      workspace_id,
      space_id: designSpace.id,
    });
  });

  it("says that a space with pages stays, and keeps it in the list", async () => {
    const user = userEvent.setup();
    serveSpaces("owner", [general, designSpace], { [`DELETE ${S}`]: () => apiFailure("conflict") });
    renderApp(path);
    await choose(user, "Design", "Delete…");
    await user.click(await screen.findByRole("button", { name: "Delete space" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The space “Design” was not deleted. It still has pages, counting the ones in the trash and pages you cannot see. Move them or delete them for good, then delete the space.",
    );
    // Behind the open question, which hides the page from a screen reader.
    expect(screen.getByRole("row", { name: /^Design/, hidden: true })).toBeInTheDocument();
  });

  it("does not say that only the owner can open a private space once they are a guest", async () => {
    serveSpaces("guest", [mine]);
    renderApp(path);
    const line = await row("Private");
    expect(line).toHaveTextContent(
      "Your private space from before you were a guest. An admin may have taken it over.",
    );
    expect(line).not.toHaveTextContent("Only you can open it");
  });

  it("marks the list as out of date when it could not be read after a change, and offers nothing", async () => {
    const user = userEvent.setup();
    let down = false;
    serveSpaces("owner", [general, designSpace], {
      [`DELETE ${S}`]: () => {
        down = true;
        return null;
      },
      [`GET ${W}/spaces`]: () => (down ? apiFailure("unavailable") : [general, designSpace]),
    });
    renderApp(path);
    await choose(user, "Design", "Delete…");
    await user.click(await screen.findByRole("button", { name: "Delete space" }));
    expect(
      await screen.findByText(
        "The list of spaces could not be reloaded, so it may be out of date. Nothing can be changed here until it is.",
      ),
    ).toBeInTheDocument();
    await waitFor(() =>
      expect(screen.queryByRole("button", { name: /^Actions for/ })).not.toBeInTheDocument(),
    );
  });

  it("says that a deletion is not known to have happened when no answer came", async () => {
    const user = userEvent.setup();
    serveSpaces("owner", [general, designSpace], {
      [`DELETE ${S}`]: () => {
        throw new TypeError("Failed to fetch");
      },
    });
    renderApp(path);
    await choose(user, "Design", "Delete…");
    await user.click(await screen.findByRole("button", { name: "Delete space" }));
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("We don't know if this went through.");
    expect(alert).not.toHaveTextContent("was not deleted");
  });

  it("does not let a private space be told apart only by its menu", async () => {
    serveSpaces("owner", [mine]);
    renderApp(path);
    expect(await row("Private")).toHaveTextContent(
      "Your private space. Only you can open it, and it keeps its name.",
    );
  });
});
