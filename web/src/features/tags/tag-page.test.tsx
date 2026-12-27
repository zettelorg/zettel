import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { PageList, WorkspaceRole } from "@/api/types";
import { SECOND_PRESS_MS } from "@/lib/one-press";
import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { aNode } from "@/test/pages";
import { aWorkspace } from "@/test/people";
import { openApp, W } from "@/test/workspace";

import { plan, tagServer, work } from "./testing";

const path = `/w/family/tags/${work.id}`;
const budget = aNode(8, { title: "Budget", icon: "💰" });

function open(role: WorkspaceRole, list: () => PageList, more: MockHandlers = {}) {
  const server = tagServer();
  return openApp({
    pages: [{ ...plan, title: "Plan, renamed" }, budget],
    at: path,
    me: { workspaces: [aWorkspace({ role })] },
    more: { ...server.handlers, [`GET ${W}/tags/{tag_id}/pages`]: list, ...more },
  }).then((app) => ({ ...app, server }));
}

const both = (): PageList => ({ pages: [plan, budget], next: null });
const none = (): PageList => ({ pages: [], next: null });

describe("the page of a tag", () => {
  it("lists the pages that have it, with the titles as the tree has them now", async () => {
    await open("member", both);
    expect(await screen.findByRole("heading", { level: 1, name: "Work" })).toBeInTheDocument();
    const list = await screen.findByRole("list", { name: "Pages with the tag Work" });
    const links = within(list).getAllByRole("link");
    expect(links.map((link) => link.textContent)).toEqual([
      expect.stringContaining("Plan, renamed"),
      expect.stringContaining("Budget"),
    ]);
    expect(links[1]).toHaveAttribute("href", expect.stringContaining("/w/family/p/budget-"));
    expect(screen.getByText("On 2 pages that you can open.")).toBeInTheDocument();
  });

  it("asks for the next part when there is one, and says that there is", async () => {
    const parts: PageList[] = [
      { pages: [plan], next: plan.id },
      { pages: [budget], next: null },
    ];
    const { api, user } = await open("member", () => parts.shift() ?? none());
    expect(await screen.findByText("On more than 1 page that you can open.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Show more" }));
    expect(await screen.findByText("On 2 pages that you can open.")).toBeInTheDocument();
    expect(api.calls(`GET ${W}/tags/{tag_id}/pages`).at(-1)?.query).toEqual({ after: plan.id });
    expect(screen.queryByRole("button", { name: "Show more" })).not.toBeInTheDocument();
    // The button is gone with the last part: the focus is on the first page that came.
    const list = screen.getByRole("list", { name: "Pages with the tag Work" });
    await waitFor(() => expect(within(list).getByRole("link", { name: /Budget/ })).toHaveFocus());
  });

  it("says how a page gets the tag while none has it", async () => {
    await open("member", none);
    expect(await screen.findByText("No page that you can open has this tag")).toBeInTheDocument();
    expect(screen.getByText(/type its name there and press Enter/)).toBeInTheDocument();
  });

  it("says that the pages could not be loaded instead of saying there are none", async () => {
    await open("member", none, {
      [`GET ${W}/tags/{tag_id}/pages`]: () => apiFailure("unavailable"),
    });
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not load the pages with this tag.",
    );
    expect(screen.queryByText("No page that you can open has this tag")).not.toBeInTheDocument();
  });

  it("says that a tag is not there, for one that was deleted or is unknown to a guest", async () => {
    const app = await openApp({
      pages: [plan],
      at: `/w/family/tags/${testId("TagId", 999)}`,
      me: { workspaces: [aWorkspace({ role: "guest" })] },
      more: tagServer().handlers,
    });
    expect(await screen.findByText("This tag is not here")).toBeInTheDocument();
    expect(
      screen.getByText("It was deleted, or it is on no page that is shared with you."),
    ).toBeInTheDocument();
    expect(app.api.calls(`GET ${W}/tags/{tag_id}/pages`)).toHaveLength(0);
  });

  it("reads its pages again when a page changed or went: that is how a tag on a page is told", async () => {
    let pages = [plan];
    const { say, api } = await open("member", () => ({ pages, next: null }), {
      [`GET ${W}/pages`]: () => [budget],
    });
    const list = await screen.findByRole("list", { name: "Pages with the tag Work" });
    expect(within(list).getAllByRole("link")).toHaveLength(1);
    pages = [plan, budget];
    say({ type: "pages_changed", page_ids: [budget.id] });
    await waitFor(() => expect(within(list).getAllByRole("link")).toHaveLength(2));
    pages = [budget];
    say({ type: "pages_removed", page_ids: [plan.id] });
    await waitFor(() => expect(within(list).getAllByRole("link")).toHaveLength(1));
    expect(api.calls(`GET ${W}/tags/{tag_id}/pages`)).toHaveLength(3);
  });

  it("leaves for the missing tag's screen when somebody deletes the tag meanwhile", async () => {
    const { server, say } = await open("member", both);
    await screen.findByRole("heading", { level: 1, name: "Work" });
    server.drop(work);
    say({ type: "tags_changed" });
    expect(await screen.findByText("This tag is not here")).toBeInTheDocument();
  });
});

describe("what each role may do with a tag", () => {
  const buttons = () =>
    screen
      .queryAllByRole("button", { name: /^(Rename|Colour|Delete…)$/ })
      .map((button) => button.textContent);

  it("offers a guest nothing", async () => {
    await open("guest", both);
    await screen.findByRole("list", { name: "Pages with the tag Work" });
    expect(buttons()).toEqual([]);
  });

  it("offers a member the name and the colour", async () => {
    await open("member", both);
    await screen.findByRole("list", { name: "Pages with the tag Work" });
    expect(buttons()).toEqual(["Rename", "Colour"]);
  });

  it("offers an admin to delete it as well", async () => {
    await open("admin", both);
    await screen.findByRole("list", { name: "Pages with the tag Work" });
    expect(buttons()).toEqual(["Rename", "Colour", "Delete…"]);
  });
});

describe("changing a tag", () => {
  it("renames it, and keeps what was typed when the name is taken", async () => {
    const { user, api, server } = await open("member", both);
    await user.click(await screen.findByRole("button", { name: "Rename" }));
    const dialog = await screen.findByRole("dialog", { name: "Rename tag" });
    const name = within(dialog).getByLabelText("Name");
    expect(name).toHaveValue("Work");
    expect(within(dialog).getByRole("button", { name: "Rename" })).toBeDisabled();

    api.mock({
      [`PATCH ${W}/tags/{tag_id}`]: () =>
        apiFailure("conflict", { field: "name", message: "a tag has this name" }),
    });
    await user.clear(name);
    await user.type(name, "  home ");
    await user.click(within(dialog).getByRole("button", { name: "Rename" }));
    expect(
      await within(dialog).findByText(
        "There is a tag with this name already. Two tags may not differ in capital letters only.",
      ),
    ).toBeInTheDocument();
    expect(name).toHaveValue("  home ");

    api.mock({
      [`PATCH ${W}/tags/{tag_id}`]: ({ body }) => {
        const next = { ...work, name: body.edit === "rename" ? body.name : work.name };
        server.put(next);
        return next;
      },
    });
    await user.clear(name);
    await user.type(name, "Job");
    // A form takes a press within a second of the last one for the second of a double press.
    vi.spyOn(Date, "now").mockReturnValue(Date.now() + 2 * SECOND_PRESS_MS);
    await user.click(within(dialog).getByRole("button", { name: "Rename" }));
    expect(await screen.findByRole("heading", { level: 1, name: "Job" })).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(api.calls(`PATCH ${W}/tags/{tag_id}`).at(-1)?.body).toEqual({
      edit: "rename",
      name: "Job",
    });
  });

  it("says in the form that nobody knows whether the tag was renamed, when no answer came", async () => {
    const { user } = await open("member", both, {
      [`PATCH ${W}/tags/{tag_id}`]: () => apiFailure("unavailable"),
    });
    await user.click(await screen.findByRole("button", { name: "Rename" }));
    const dialog = await screen.findByRole("dialog", { name: "Rename tag" });
    await user.clear(within(dialog).getByLabelText("Name"));
    await user.type(within(dialog).getByLabelText("Name"), "Job");
    await user.click(within(dialog).getByRole("button", { name: "Rename" }));
    const said = await within(dialog).findByText(/^We don't know if “Work” was renamed\./);
    expect(said).toHaveTextContent("The server did not say.");
    expect(dialog).not.toHaveTextContent(/try again/i);
  });

  it("shows another colour at once, and takes it back with a sentence when refused", async () => {
    const { user, api } = await open("member", both, {
      [`PATCH ${W}/tags/{tag_id}`]: () => apiFailure("not_found"),
    });
    await user.click(await screen.findByRole("button", { name: "Colour" }));
    const colours = await screen.findByRole("group", { name: "Colour" });
    expect(within(colours).getByRole("radio", { name: "Blue" })).toBeChecked();
    await user.click(within(colours).getByRole("radio", { name: "Rose" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The colour of “Work” was not changed. This tag does not exist any more.",
    );
    expect(api.calls(`PATCH ${W}/tags/{tag_id}`)[0]?.body).toEqual({
      edit: "set_color",
      color: "rose",
    });
  });

  it("asks before deleting, with the number of pages, and leaves for the workspace after", async () => {
    const { user, api, server, router } = await open("admin", both, {
      [`DELETE ${W}/tags/{tag_id}`]: () => null,
    });
    await screen.findByText("On 2 pages that you can open.");
    await user.click(screen.getByRole("button", { name: "Delete…" }));
    const question = await screen.findByRole("alertdialog", { name: "Delete the tag “Work”?" });
    expect(question).toHaveTextContent(
      "It is on 2 pages that you can open. It is taken off every page, also off pages that you cannot see. The pages themselves stay as they are. This cannot be undone.",
    );
    expect(api.calls(`DELETE ${W}/tags/{tag_id}`)).toHaveLength(0);
    server.drop(work);
    await user.click(within(question).getByRole("button", { name: "Delete tag" }));
    await waitFor(() => expect(router.state.location.pathname).toBe("/w/family"));
    expect(api.calls(`DELETE ${W}/tags/{tag_id}`)[0]?.path).toMatchObject({ tag_id: work.id });
    expect(await screen.findByText("The tag “Work” was deleted.")).toBeInTheDocument();
  });
});
