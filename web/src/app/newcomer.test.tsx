import { act, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { Space, WorkspaceRole } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { daysFromNow, testId, testSlug } from "@/test/ids";
import { listOf } from "@/test/lists";
import { aChild, aNode, aSpace } from "@/test/pages";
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
      "Spaces are sections of Family, one for each topic. Whoever can open a space can open its pages, except restricted ones.",
    );
    expect(said).toHaveTextContent(
      "Private is for your own pages. Nobody else can open them, unless you share one.",
    );
    await user.click(within(said).getByRole("button", { name: "Got it" }));
    expect(said).not.toBeInTheDocument();
    // The button is gone, and Tab goes on from the top of the screen.
    expect(screen.getByRole("heading", { level: 1, name: "Family" })).toHaveFocus();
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
  it("is behind the heading, which says what a space is", async () => {
    const { user, api } = await as("admin", { more: making() });
    await pages();
    await user.click(screen.getByRole("button", { name: "About spaces" }));
    const about = await screen.findByRole("dialog", { name: "About spaces" });
    expect(about).toHaveTextContent(
      "A space is a section of Family for one topic. Whoever can open a space can open its pages, except restricted ones.",
    );
    await user.click(within(about).getByRole("button", { name: "New space…" }));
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
    const about = await screen.findByRole("dialog", { name: "About spaces" });
    // Read out as well as drawn: what a screen reader skips would leave her with nothing.
    for (const words of [
      /^A space is a section of Family/,
      "The admins of Family make new spaces.",
    ]) {
      expect(within(about).getByText(words).closest("[aria-hidden=true]")).toBeNull();
    }
    expect(within(about).queryByRole("button")).not.toBeInTheDocument();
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

describe("the sections of the sidebar", () => {
  it("has the heading of the spaces for an admin before there is one, and for nobody else", async () => {
    const { user, unmount } = await as("admin", { spaces: [mine], pages: [] });
    await pages();
    await user.click(screen.getByRole("button", { name: "About spaces" }));
    expect(await screen.findByRole("button", { name: "New space…" })).toBeInTheDocument();
    expect(screen.getByText("“New page” starts a page in Private.")).toBeInTheDocument();
    unmount();
    await as("member", { spaces: [mine], pages: [] });
    await pages();
    expect(screen.queryByRole("button", { name: "About spaces" })).not.toBeInTheDocument();
  });

  it.each([
    ["view", "“New page” starts a page in Private."],
    ["edit", "“New page” starts a page in Private. The + beside a space starts one there."],
  ] as const)("speaks of a + only where there is one: %s", async (level, words) => {
    await as("member", { spaces: [{ ...engineering, level }, mine], pages: [] });
    await pages();
    expect(screen.getByText(words)).toBeInTheDocument();
  });

  it("has what Private is read out with what can be chosen there", async () => {
    const { user } = await as("member");
    await pages();
    const own = screen.getByRole("treeitem", { name: "Private" });
    await user.hover(own);
    await user.click(within(own).getByRole("button", { name: "More for Private" }));
    expect(await screen.findByRole("menuitem", { name: "New page" })).toHaveAccessibleDescription(
      "For your own pages. Nobody else can open them, unless you share one.",
    );
  });

  it("takes the form for a space away with the workspace that it is of", async () => {
    const work = aWorkspace({ id: testId("WorkspaceId", 2), name: "Work", slug: testSlug("work") });
    const app = await openApp({
      pages: [plan],
      me: { workspaces: [aWorkspace({ role: "admin" }), { ...work, role: "admin" }] },
    });
    await pages();
    await app.user.click(screen.getByRole("button", { name: "About spaces" }));
    await app.user.click(await screen.findByRole("button", { name: "New space…" }));
    await screen.findByRole("dialog", { name: "New space" });
    await act(() => app.router.navigate({ to: "/w/$slug", params: { slug: "work" } }));
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "New space" })).not.toBeInTheDocument(),
    );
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
    // The offer is no answer to Enter.
    await waitFor(() => expect(within(dialog).getByLabelText("Name")).toHaveFocus());
    await user.keyboard("Garden");
    await user.click(within(dialog).getByRole("button", { name: "New space instead…" }));
    const space = await screen.findByRole("dialog", { name: "New space" });
    expect(within(space).getByLabelText("Name")).toHaveValue("Garden");
    await waitFor(() => expect(dialog).not.toBeInTheDocument());
  });

  it("offers a guest no space, who could not open one", async () => {
    const { dialog } = await ask("guest");
    expect(within(dialog).queryByRole("note")).not.toBeInTheDocument();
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
  const letter = aNode(2, { title: "Letter", space_id: mine.id, in_space_id: mine.id });
  const answer = aChild(4, 2, { title: "Answer", in_space_id: mine.id });

  /** What is asked before the page goes to "Engineering". */
  async function leaving(name: string) {
    const { user, api } = await as("member", { pages: [plan, letter, answer] });
    api.mock({ [`POST ${P}/{page_id}/move`]: () => apiFailure("access_would_change") });
    await pages();
    act(() => screen.getByRole("treeitem", { name: "Letter" }).focus());
    await user.keyboard("{ArrowRight}");
    const row = await screen.findByRole("treeitem", { name });
    await user.hover(row);
    await user.click(within(row).getByRole("button", { name: `More for ${name}` }));
    await user.click(await screen.findByRole("menuitem", { name: "Move to…" }));
    const move = await screen.findByRole("dialog", { name: `Move “${name}” to` });
    await user.click(within(move).getByRole("treeitem", { name: "Engineering" }));
    const asked = await screen.findByRole("alertdialog", {
      name: `Move “${name}” to Engineering?`,
    });
    return { user, api, asked };
  }

  it("is said to be for more people, and that nobody loses it", async () => {
    const { asked } = await leaving("Letter");
    expect(asked).toHaveTextContent("Everyone who can open Engineering will be able to open");
    expect(asked).not.toHaveTextContent("lose");
  });

  it("is said to be lost to whoever could open it by the page above", async () => {
    const { asked } = await leaving("Answer");
    expect(asked).toHaveTextContent(
      "People who can open it only because of where it is now will lose it.",
    );
  });

  it("is asked about in the same words while the yes is on its way", async () => {
    const { user, api, asked } = await leaving("Letter");
    const said = asked.textContent;
    api.mock({ [`POST ${P}/{page_id}/move`]: () => new Promise<never>(() => undefined) });
    await user.click(within(asked).getByRole("button", { name: "Move" }));
    await waitFor(() => expect(api.calls(`POST ${P}/{page_id}/move`)).toHaveLength(2));
    // The tree shows it there already: "Private" has nothing left.
    expect(await screen.findByText("No pages yet. Only you see them.")).toBeInTheDocument();
    expect(asked.textContent).toBe(said);
  });
});
