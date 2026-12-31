import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { Space, WorkspaceRole } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { daysFromNow, testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { aNode, aSpace } from "@/test/pages";
import { aWorkspace } from "@/test/people";
import { engineering, mine, openApp, P, W, type Opening } from "@/test/workspace";

const plan = aNode(1, { title: "Plan" });
const garden = aSpace(3, { name: "Garden" });

/** "Family" as somebody with this role sees it. They may make workspaces. */
const as = (role: WorkspaceRole, more: Partial<Opening> = {}) =>
  openApp({ pages: [plan], me: { workspaces: [aWorkspace({ role })] }, ...more });

const pages = () => screen.findByRole("tree", { name: "Pages" });
const where = () => screen.queryByRole("region", { name: "Where pages go" });

/** The server makes "Garden", and lists it from then on. */
function making() {
  let spaces: Space[] = [engineering, mine];
  return {
    [`GET ${W}/spaces`]: () => listOf(spaces),
    [`POST ${W}/spaces`]: () => {
      spaces = [engineering, garden, mine];
      return garden;
    },
  };
}

describe("the first look at a workspace", () => {
  it("says what spaces and Private are, until it was read", async () => {
    const { user, unmount } = await as("member");
    const said = await screen.findByRole("region", { name: "Where pages go" });
    expect(said).toHaveTextContent(
      "Spaces are sections of Family, one for each topic. Whoever can open a space can open its pages.",
    );
    expect(said).toHaveTextContent(
      "Private is for your own pages. Nobody else can open them, unless you share one.",
    );
    await user.click(within(said).getByRole("button", { name: "Got it" }));
    expect(said).not.toBeInTheDocument();
    unmount();

    await as("member");
    await screen.findByText("The pages you open are listed here, the last one first.");
    await pages();
    expect(where()).not.toBeInTheDocument();
  });

  it("says nothing to somebody who has opened a few pages, on whatever device that was", async () => {
    const opened = [1, 2, 3].map((n) => ({
      page_id: testId("PageId", n),
      visited_at: daysFromNow(-n),
      score_milli: 1000,
    }));
    await as("member", { more: { [`GET ${W}/recent`]: () => listOf(opened) } });
    await pages();
    await screen.findByRole("heading", { name: "Recently opened" });
    expect(where()).not.toBeInTheDocument();
  });

  it("speaks of no spaces to a guest, who has none", async () => {
    await as("guest");
    await pages();
    await screen.findByRole("heading", { name: "Recently opened" });
    expect(where()).not.toBeInTheDocument();
  });
});

describe("the way to a new space", () => {
  it("is in the menu of the heading, which says what a space is", async () => {
    const { user, api } = await as("admin", { more: making() });
    await pages();
    await user.click(screen.getByRole("button", { name: "About spaces" }));
    const menu = await screen.findByRole("menu");
    expect(menu).toHaveTextContent(
      "A space is a section of Family for one topic. Whoever can open it can open its pages.",
    );
    await user.click(within(menu).getByRole("menuitem", { name: "New space…" }));
    const form = await screen.findByRole("dialog", { name: "New space" });
    await user.type(within(form).getByLabelText("Name"), "Garden");
    await user.click(within(form).getByRole("button", { name: "Create space" }));
    expect(
      await screen.findByText("“Garden” is in the sidebar, under Spaces."),
    ).toBeInTheDocument();
    expect(api.calls(`POST ${W}/spaces`)).toHaveLength(1);
  });

  it("is said to be the admins' to whoever cannot make one", async () => {
    const { user } = await as("member");
    await pages();
    await user.click(screen.getByRole("button", { name: "About spaces" }));
    const menu = await screen.findByRole("menu");
    expect(menu).toHaveTextContent("The admins of Family make new spaces.");
    expect(within(menu).queryByRole("menuitem")).not.toBeInTheDocument();
    await user.keyboard("{Escape}");
    await user.keyboard("{Control>}k{/Control}");
    await user.type(await screen.findByRole("combobox"), ">");
    await screen.findByRole("option", { name: /^New page in Private/ });
    expect(screen.queryByRole("option", { name: /New space/ })).not.toBeInTheDocument();
  });

  it("is in the menu of a space and in the quick switcher", async () => {
    const { user } = await as("owner");
    await pages();
    const space = screen.getByRole("treeitem", { name: "Engineering" });
    await user.click(within(space).getByRole("button", { name: "More for Engineering" }));
    await user.click(await screen.findByRole("menuitem", { name: "New space…" }));
    const form = await screen.findByRole("dialog", { name: "New space" });
    await user.click(within(form).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());

    await user.keyboard("{Control>}k{/Control}");
    await user.type(await screen.findByRole("combobox"), ">new space");
    await user.click(await screen.findByRole("option", { name: /New space/ }));
    expect(await screen.findByRole("dialog", { name: "New space" })).toBeInTheDocument();
  });

  it("is where a page is put somewhere, and the page still goes where it was to go", async () => {
    const { user, api, say } = await as("admin", { more: making() });
    api.mock({ [`POST ${P}/{page_id}/move`]: () => new Promise<never>(() => undefined) });
    await pages();
    const row = screen.getByRole("treeitem", { name: "Plan" });
    await user.hover(row);
    await user.click(within(row).getByRole("button", { name: "More for Plan" }));
    await user.click(await screen.findByRole("menuitem", { name: "Move to…" }));
    const move = await screen.findByRole("dialog", { name: "Move “Plan” to" });
    expect(move).toHaveTextContent(
      "Choose the space or the page to put it in. The place decides who can open a page, unless it is restricted.",
    );
    await user.click(within(move).getByRole("button", { name: "New space…" }));
    const form = await screen.findByRole("dialog", { name: "New space" });
    await user.type(within(form).getByLabelText("Name"), "Garden");
    await user.click(within(form).getByRole("button", { name: "Create space" }));
    await waitFor(() => expect(form).not.toBeInTheDocument());
    say({ type: "spaces_changed", space_ids: [garden.id] });
    await user.click(await within(move).findByRole("treeitem", { name: "Garden" }));
    await waitFor(() => expect(api.calls(`POST ${P}/{page_id}/move`)).toHaveLength(1));
    expect(api.calls(`POST ${P}/{page_id}/move`)[0]?.body).toMatchObject({ space_id: garden.id });
  });
});

describe("before a second workspace", () => {
  const ask = async (role: WorkspaceRole) => {
    const app = await as(role);
    await pages();
    await app.user.click(screen.getByRole("button", { name: /^Family, switch workspace/ }));
    await app.user.click(await screen.findByRole("menuitem", { name: "New workspace…" }));
    return { ...app, dialog: await screen.findByRole("dialog", { name: "New workspace" }) };
  };

  it("says when a workspace is right and when a space, and leads to the space", async () => {
    const { user, dialog } = await ask("owner");
    expect(dialog).toHaveTextContent(
      "A workspace is a separate group of people with pages of its own. You become its owner.",
    );
    expect(within(dialog).getByRole("note")).toHaveTextContent(
      "Make one for other people. For another topic with the same people, a space in Family is enough.",
    );
    await user.click(within(dialog).getByRole("button", { name: "New space instead…" }));
    expect(await screen.findByRole("dialog", { name: "New space" })).toBeInTheDocument();
    await waitFor(() => expect(dialog).not.toBeInTheDocument());
  });

  it("says who makes spaces to whoever cannot", async () => {
    const { dialog } = await ask("member");
    expect(within(dialog).getByRole("note")).toHaveTextContent(
      "a space in Family is enough. The admins of Family make new spaces.",
    );
    expect(within(dialog).queryByRole("button", { name: /New space/ })).not.toBeInTheDocument();
  });
});

describe("a page that leaves Private", () => {
  it("is said to be for more people, and that nobody loses it", async () => {
    const letter = aNode(2, { title: "Letter", space_id: mine.id, in_space_id: mine.id });
    const { user, api } = await as("member", { pages: [plan, letter] });
    api.mock({ [`POST ${P}/{page_id}/move`]: () => apiFailure("access_would_change") });
    await pages();
    const row = screen.getByRole("treeitem", { name: "Letter" });
    await user.hover(row);
    await user.click(within(row).getByRole("button", { name: "More for Letter" }));
    await user.click(await screen.findByRole("menuitem", { name: "Move to…" }));
    const move = await screen.findByRole("dialog", { name: "Move “Letter” to" });
    await user.click(within(move).getByRole("treeitem", { name: "Engineering" }));
    const asked = await screen.findByRole("alertdialog", { name: "Move “Letter” to Engineering?" });
    expect(asked).toHaveTextContent("Everyone who can open Engineering will be able to open");
    expect(asked).not.toHaveTextContent("lose");
  });
});
