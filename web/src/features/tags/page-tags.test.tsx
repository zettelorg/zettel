import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { READ_AFTER_MS } from "@/features/changes";
import { apiFailure } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { listOf } from "@/test/lists";
import { aWorkspace } from "@/test/people";
import { found } from "@/test/search";
import { addressOf, openApp, W } from "@/test/workspace";

import {
  aTag,
  chipNames,
  home,
  ideas,
  openPlan,
  plan,
  planFor,
  slowHands,
  tagField,
  tagServer,
  work,
} from "./testing";

const P = `${W}/pages/{page_id}`;

const field = tagField;
const chips = chipNames;

describe("the tags of a page", () => {
  it("are shown under its title, each leading to the pages that have it", async () => {
    const { tags } = await openPlan(tagServer([home, ideas, work], [work, home]));
    await waitFor(() => expect(chips(tags)).toEqual(["Home", "Work"]));
    expect(within(tags).getByRole("link", { name: "Work" })).toHaveAttribute(
      "href",
      `/w/family/tags/${work.id}`,
    );
  });

  it("are added one after another: type, Enter, type, Enter, and the field keeps the focus", async () => {
    const server = tagServer();
    const { tags, user, api } = await openPlan(server);
    const input = await field();
    await user.click(input);
    await user.keyboard("wor{Enter}");
    expect(input).toHaveValue("");
    expect(input).toHaveFocus();
    await user.keyboard("Garden{Enter}");
    expect(input).toHaveValue("");
    expect(input).toHaveFocus();

    await waitFor(() => expect(server.onPage()).toEqual(["Garden", "Work"]));
    // In the order they were typed in, though the server lists them by name.
    await waitFor(() => expect(api.calls(`GET ${P}/tags`).length).toBeGreaterThan(1));
    expect(chips(tags)).toEqual(["Work", "Garden"]);
    expect(api.calls(`POST ${W}/tags`)).toHaveLength(1);
    expect(api.calls(`POST ${W}/tags`)[0]?.body).toMatchObject({ name: "Garden" });
  });

  it("says in the list that a tag will be made, and afterwards that it was", async () => {
    const { user } = await openPlan(tagServer());
    await user.click(await field());
    await user.keyboard("Garden");
    const offer = await screen.findByRole("option", { name: /New tag\s*Garden/ });
    expect(offer).toHaveAttribute("aria-selected", "true");
    await user.keyboard("{Enter}");
    expect(await screen.findByText("Made the tag Garden and added it.")).toBeInTheDocument();
  });

  it("shows a tag at once, before the server has answered", async () => {
    const server = tagServer();
    const answer = deferred();
    const { tags, user } = await openPlan(server, {
      more: {
        [`PUT ${P}/tags/{tag_id}`]: ({ path }) =>
          answer.promise.then(() => ({ id: path.page_id, tags: [] })),
      },
    });
    await user.click(await field());
    await user.keyboard("idea{Enter}");
    expect(chips(tags)).toEqual(["Ideas"]);
    // Not said to be added before it is.
    expect(screen.queryByText("Added the tag Ideas.")).not.toBeInTheDocument();
    answer.resolve();
    expect(await screen.findByText("Added the tag Ideas.")).toBeInTheDocument();
  });

  it("takes a tag back that the server refuses, and says why", async () => {
    const server = tagServer();
    const { tags, user } = await openPlan(server, {
      more: {
        [`PUT ${P}/tags/{tag_id}`]: () =>
          apiFailure("conflict", { message: "a page has at most 100 tags" }),
      },
    });
    await user.click(await field());
    await user.keyboard("idea{Enter}");
    expect(await within(tags).findByRole("alert")).toHaveTextContent(
      "“Ideas” was not added. A page has at most 100 tags",
    );
    expect(chips(tags)).toEqual([]);
    expect(await field()).toHaveFocus();
  });

  it("puts the name of a new tag back into the field when it was not added", async () => {
    const { tags, user } = await openPlan(tagServer(), {
      more: { [`POST ${W}/tags`]: () => apiFailure("unavailable") },
    });
    await user.click(await field());
    await user.keyboard("Garden shed{Enter}");
    expect(await within(tags).findByRole("alert")).toHaveTextContent("“Garden shed”");
    await waitFor(async () => expect(await field()).toHaveValue("Garden shed"));
  });

  it("brings a tag back where it was when the server refuses to take it off", async () => {
    const server = tagServer([home, ideas, work], [work, home, ideas]);
    const { tags, user } = await openPlan(server, {
      more: { [`DELETE ${P}/tags/{tag_id}`]: () => apiFailure("page_trashed") },
    });
    await waitFor(() => expect(chips(tags)).toEqual(["Home", "Ideas", "Work"]));
    await user.click(within(tags).getByRole("button", { name: "Remove the tag Ideas" }));
    expect(await within(tags).findByRole("alert")).toHaveTextContent(
      "“Ideas” was not removed. The page is in the trash.",
    );
    expect(chips(tags)).toEqual(["Home", "Ideas", "Work"]);
  });

  it("puts the focus on the tag beside one that was taken off, and opens nothing", async () => {
    const { tags, user } = await openPlan(tagServer([home, ideas, work], [work, home, ideas]));
    const pause = slowHands();
    await waitFor(() => expect(chips(tags)).toEqual(["Home", "Ideas", "Work"]));
    await user.click(within(tags).getByRole("button", { name: "Remove the tag Ideas" }));
    expect(within(tags).getByRole("button", { name: "Remove the tag Work" })).toHaveFocus();
    pause();
    await user.click(within(tags).getByRole("button", { name: "Remove the tag Work" }));
    expect(within(tags).getByRole("button", { name: "Remove the tag Home" })).toHaveFocus();
    // With the last one gone, the field has it, and its list stays closed over the text.
    pause();
    await user.click(within(tags).getByRole("button", { name: "Remove the tag Home" }));
    expect(await field()).toHaveFocus();
    expect(await field()).toHaveAttribute("aria-expanded", "false");
  });

  it("uses the tag that the server says is the same, where its letters differ from ours", async () => {
    const strasse = aTag(60, "Straße", "rose");
    const server = tagServer([strasse]);
    const { tags, user } = await openPlan(server, {
      more: {
        // To the server "STRASSE" is taken. To this browser the two are not the same name.
        [`POST ${W}/tags`]: () =>
          apiFailure("conflict", { field: "name", message: "a tag has this name" }),
        [`GET ${W}/tags`]: ({ query }) => ("name" in query ? listOf([strasse]) : listOf([])),
      },
    });
    await user.click(await field());
    await user.keyboard("STRASSE{Enter}");
    await waitFor(() => expect(server.onPage()).toEqual(["Straße"]));
    await waitFor(() => expect(chips(tags)).toEqual(["Straße"]));
    expect(within(tags).queryByRole("alert")).not.toBeInTheDocument();
  });

  it("does not say that a tag was not added when no answer came: it may be there", async () => {
    const server = tagServer();
    const { tags, user, api } = await openPlan(server, {
      more: {
        [`PUT ${P}/tags/{tag_id}`]: ({ path }) => {
          // The server stores it, and the answer is lost on the way.
          server.tag({ ...ideas, id: path.tag_id });
          throw new TypeError("Failed to fetch");
        },
      },
    });
    await user.click(await field());
    await user.keyboard("idea{Enter}");
    const alert = await within(tags).findByRole("alert");
    expect(alert).toHaveTextContent("We don't know if “Ideas” was added.");
    expect(alert).not.toHaveTextContent("was not added");
    // What is there was asked for again, and is shown.
    await waitFor(() => expect(chips(tags)).toEqual(["Ideas"]));
    expect(api.calls(`GET ${P}/tags`).length).toBeGreaterThan(1);
  });

  it("goes on saying what failed while the next tag is typed, until it can have been read", async () => {
    const server = tagServer();
    const { tags, user, api } = await openPlan(server, {
      more: { [`PUT ${P}/tags/{tag_id}`]: () => apiFailure("page_trashed") },
    });
    const pass = slowHands();
    await user.click(await field());
    await user.keyboard("idea{Enter}");
    expect(await within(tags).findByRole("alert")).toHaveTextContent("“Ideas” was not added.");
    api.mock(server.handlers);
    // The next tag is typed in the moment the refusal arrives: Enter must not wipe it unread.
    await user.keyboard("hom{Enter}");
    await waitFor(() => expect(chips(tags)).toEqual(["Home"]));
    expect(within(tags).getByRole("alert")).toHaveTextContent("“Ideas” was not added.");
    // Once it was there long enough to be read, going on takes it away.
    pass(READ_AFTER_MS);
    await user.keyboard("wor{Enter}");
    await waitFor(() => expect(chips(tags)).toEqual(["Home", "Work"]));
    expect(within(tags).queryByRole("alert")).not.toBeInTheDocument();
  });

  it("uses the tag that somebody made in the same moment instead of failing", async () => {
    const server = tagServer();
    const { tags, user, api } = await openPlan(server);
    await user.click(await field());
    await user.keyboard("Garden");
    await screen.findByRole("option", { name: /New tag/ });
    // Between the offer and Enter, somebody else makes it.
    server.put(aTag(50, "garden", "rose"));
    await user.keyboard("{Enter}");
    await waitFor(() => expect(server.onPage()).toEqual(["garden"]));
    await waitFor(() => expect(chips(tags)).toEqual(["garden"]));
    expect(api.calls(`GET ${W}/tags`).map(({ query }) => query["name"])).toContain("Garden");
    expect(within(tags).queryByRole("alert")).not.toBeInTheDocument();
    expect(await screen.findByText("Added the tag garden.")).toBeInTheDocument();
  });
});

describe("who may do what with the tags of a page", () => {
  it("shows a reader the tags without a field or a way to take one off", async () => {
    const { tags } = await openPlan(tagServer([work], [work]), { pages: [planFor("view")] });
    await waitFor(() => expect(chips(tags)).toEqual(["Work"]));
    expect(screen.queryByRole("combobox", { name: "Add a tag" })).not.toBeInTheDocument();
    expect(within(tags).queryByRole("button")).not.toBeInTheDocument();
  });

  it("shows a reader nothing at all on a page without tags, and does not ask for every tag", async () => {
    const server = tagServer();
    const { api } = await openApp({
      pages: [planFor("view")],
      at: addressOf(plan),
      more: server.handlers,
    });
    await waitFor(() => expect(api.calls(`GET ${P}/tags`)).not.toHaveLength(0));
    await screen.findByRole("heading", { name: "Plan" });
    expect(screen.queryByRole("region", { name: "Tags" })).not.toBeInTheDocument();
    expect(api.calls(`GET ${W}/tags`)).toHaveLength(0);
  });

  it("offers a guest the tags they know and no new one, and says why", async () => {
    const { user, api } = await openPlan(tagServer([home, work]), {
      me: { workspaces: [aWorkspace({ role: "guest" })] },
    });
    await user.click(await field());
    await user.keyboard("Garden");
    // Said to a screen reader as well, in a place of its own.
    expect(
      await screen.findAllByText(
        "No tag is called “Garden”. As a guest you can add the tags you see, but not make new ones.",
      ),
    ).toHaveLength(2);
    expect(screen.queryByRole("option")).not.toBeInTheDocument();
    await user.keyboard("{Enter}");
    expect(api.calls(`POST ${W}/tags`)).toHaveLength(0);
    expect(await field()).toHaveValue("Garden");

    await user.clear(await field());
    await user.keyboard("ho{Enter}");
    await waitFor(() => expect(api.calls(`PUT ${P}/tags/{tag_id}`)).toHaveLength(1));
  });
});

describe("the list of tags", () => {
  it("is asked for once, and read by the row of a page and by the filters of a search alike", async () => {
    const server = tagServer([home, work], [work]);
    const { tags, user, api, say } = await openPlan(server, {
      more: { [`POST ${W}/search`]: () => found([]) },
    });
    await waitFor(() => expect(chips(tags)).toEqual(["Work"]));
    const all = () => api.calls(`GET ${W}/tags`).filter(({ query }) => !("name" in query));
    const before = all().length;
    await user.keyboard("{Control>}k{/Control}");
    await user.keyboard("tag:");
    const offered = await screen.findByRole("group", { name: "Tags" });
    expect(
      within(offered)
        .getAllByRole("option")
        .map((option) => option.textContent),
    ).toEqual(["Home", "Work"]);
    // The search found the list that the page had asked for.
    expect(all()).toHaveLength(before);

    // A tag that somebody renames is the same tag in both places.
    server.put({ ...work, name: "Job" });
    say({ type: "tags_changed" });
    await waitFor(() => expect(within(offered).getByRole("option", { name: "Job" })).toBeVisible());
    await user.keyboard("{Escape}{Escape}{Escape}");
    await waitFor(() => expect(chips(tags)).toEqual(["Job"]));
  });
});

describe("what the workspace says about tags", () => {
  it("reads the tags of the page again when the page is said to have changed", async () => {
    const server = tagServer([home, work], [work]);
    // The tree asks for the page that changed.
    const { tags, say } = await openPlan(server, {
      more: { [`GET ${W}/pages`]: () => listOf([plan]) },
    });
    await waitFor(() => expect(chips(tags)).toEqual(["Work"]));
    server.tag(home);
    say({ type: "pages_changed", page_ids: [plan.id] });
    await waitFor(() => expect(chips(tags)).toEqual(["Work", "Home"]));
  });

  it("forgets a tag that was deleted, and shows one under its new name", async () => {
    const server = tagServer([home, work], [work, home]);
    const { tags, say } = await openPlan(server);
    await waitFor(() => expect(chips(tags)).toEqual(["Home", "Work"]));
    server.drop(home);
    server.put({ ...work, name: "Job" });
    say({ type: "tags_changed" });
    await waitFor(() => expect(chips(tags)).toEqual(["Job"]));
  });

  it("reads the tags again when what the reader may open has changed", async () => {
    const server = tagServer([home, work], [work]);
    const { tags, say, api } = await openPlan(server);
    await waitFor(() => expect(chips(tags)).toEqual(["Work"]));
    const before = api.calls(`GET ${W}/tags`).length;
    server.drop(work);
    say({ type: "access_changed" });
    await waitFor(() => expect(chips(tags)).toEqual([]));
    expect(api.calls(`GET ${W}/tags`).length).toBeGreaterThan(before);
  });
});
