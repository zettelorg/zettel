import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { WorkspacePublicLink, WorkspacePublicLinks, WorkspaceRole } from "@/api/types";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";
import { daysFromNow, testId } from "@/test/ids";
import { listOf } from "@/test/lists";
import { renderApp } from "@/test/render-app";
import { aPublicLink } from "@/test/sharing";

import { anaAs } from "../test-data";

const W = "/api/workspaces/{workspace_id}";
const LIST = `GET ${W}/public-links`;
const SWITCH = `PUT ${W}/public-links`;
const END = `DELETE ${W}/public-links/{link_id}`;
const TREE = `GET ${W}/tree`;
const path = "/w/family/settings/links";
const workspace_id = testId("WorkspaceId", 1);
const ben = { user_id: testId("UserId", 2), display_name: "Ben" };

const plan: WorkspacePublicLink = {
  page: {
    kind: "page",
    page_id: testId("PageId", 1),
    title: "Plan",
    icon: null,
  },
  link: aPublicLink({
    settings: { name: "Press", shows: "page_and_below", ends_at: null },
    last_opened_at: daysFromNow(-1),
    opened: 4,
  }),
};
const budget: WorkspacePublicLink = {
  page: { kind: "page", page_id: testId("PageId", 2), title: "", icon: null },
  link: aPublicLink({
    id: testId("PublicLinkId", 2),
    settings: { name: null, shows: "page", ends_at: daysFromNow(5) },
    made_by: null,
    kept_by: ben,
  }),
};
const diary: WorkspacePublicLink = {
  page: { kind: "hidden_page" },
  link: aPublicLink({ id: testId("PublicLinkId", 3), made_by: ben, kept_by: ben }),
};

const listed = (
  links: WorkspacePublicLink[],
  changes: Partial<WorkspacePublicLinks> = {},
): WorkspacePublicLinks => ({ allowed: "yes", items: links, next: null, ...changes });

function serve(
  first: WorkspacePublicLinks,
  more: MockHandlers = {},
  role: WorkspaceRole = "admin",
) {
  let now = first;
  const api = mockApi({
    "GET /api/session": () => anaAs(role),
    [LIST]: () => now,
    [TREE]: () => ({ items: [], next: null }),
    [`GET ${W}/spaces`]: () => listOf([]),
    // When a row goes, the focus that was in its question falls to the link of a row beside it,
    // and a link that has the focus asks for its page ahead. Nothing here looks at that answer.
    [`GET ${W}/pages/{page_id}`]: () => apiFailure("not_found"),
    ...more,
  });
  return {
    api,
    user: userEvent.setup(),
    change: (next: WorkspacePublicLinks) => {
      now = next;
    },
  };
}

const row = (name: RegExp) => screen.findByRole("row", { name });
const allow = () => screen.findByRole("switch", { name: "Allow public links" });

describe("the public links of a workspace", () => {
  it("lists every link with its page and its name, what it shows, who answers for it and when it ends", async () => {
    serve(listed([plan, budget, diary]));
    renderApp(path);

    const first = await row(/^Plan/);
    expect(within(first).getByRole("link", { name: "Plan" })).toHaveAttribute(
      "href",
      expect.stringMatching(/^\/w\/family\/p\//),
    );
    expect(first).toHaveTextContent(
      "“Press” · Shows the page and the pages below it · kept by Ana",
    );
    expect(first).toHaveTextContent("by Ana");
    expect(first).toHaveTextContent("Never");

    const second = await row(/^Untitled/);
    expect(second).toHaveTextContent("No name · Shows only the page · kept by Ben");
    // Whoever made it has left the workspace: nobody is named.
    expect(second).not.toHaveTextContent("by Ana");

    // A page that the reader cannot open has no name and no way to it.
    const third = await row(/^A page you cannot open/);
    expect(within(third).queryByRole("link")).not.toBeInTheDocument();
    expect(third).toHaveTextContent("kept by Ben");
    // Nor is anything said of what its link is called, not even that it has no name.
    expect(third).not.toHaveTextContent("No name");
    expect(await allow()).toBeChecked();
  });

  it("says of a link whose keeper was let go that it opens nothing for now", async () => {
    serve(listed([{ ...plan, link: { ...plan.link, standing: "rests" } }, budget]));
    renderApp(path);
    expect(await row(/^Plan/)).toHaveTextContent(/It opens nothing for now/);
    expect(await row(/^Untitled/)).not.toHaveTextContent(/opens nothing/);
  });

  it("never has an address in it", async () => {
    serve(listed([plan, budget, diary]));
    renderApp(path);
    await row(/^Plan/);
    expect(document.body).not.toHaveTextContent("/shared/");
    expect(screen.getByText(/No address is shown here/)).toBeInTheDocument();
  });

  it("says where a link is made when there is none", async () => {
    serve(listed([]));
    renderApp(path);
    expect(await screen.findByText("No public links")).toBeInTheDocument();
    expect(
      screen.getByText(
        "Somebody with full access to a page makes one in the share dialog of that page.",
      ),
    ).toBeInTheDocument();
  });

  it("asks for the next part with the id that the server gave", async () => {
    const { api, user } = serve(listed([plan]), {
      [LIST]: ({ query }) =>
        query["after"] === plan.link.id ? listed([budget]) : listed([plan], { next: plan.link.id }),
    });
    renderApp(path);
    await row(/^Plan/);
    await user.click(await screen.findByRole("button", { name: /more/i }));
    expect(await row(/^Untitled/)).toBeInTheDocument();
    expect(api.calls(LIST).map(({ query }) => query["after"] ?? null)).toEqual([
      null,
      plan.link.id,
    ]);
  });

  it.each<WorkspaceRole>(["member", "guest"])("is not for a %s, and asks nothing", async (role) => {
    const { api } = serve(listed([plan]), {}, role);
    renderApp(path);
    expect(
      await screen.findByText(/Somebody with full access to a page sees the links of that page/),
    ).toBeInTheDocument();
    expect(api.calls(LIST)).toHaveLength(0);
  });
});

describe("ending a link from the list", () => {
  const menu = async (user: ReturnType<typeof userEvent.setup>) => {
    await user.click(
      within(await row(/^Plan/)).getByRole("button", {
        name: "Actions for the public link “Press” of “Plan”",
      }),
    );
    await user.click(await screen.findByRole("menuitem", { name: "End link…" }));
    return screen.findByRole("alertdialog", { name: "End the public link “Press” of “Plan”?" });
  };

  it("asks first, ends that link of its page, and takes the row away when the server has", async () => {
    const { api, user, change } = serve(listed([plan, budget]), {
      [END]: () => {
        change(listed([budget]));
        return null;
      },
    });
    renderApp(path);
    const dialog = await menu(user);
    expect(dialog).toHaveTextContent(
      "Its address stops working at once, for everybody who has it. If the page has other links, they go on working. This cannot be undone: an ended link never works again, and a new link has a new address.",
    );
    // Still listed behind the question: nothing is shown as gone before it is.
    expect(screen.getByRole("row", { name: /^Plan/, hidden: true })).toBeInTheDocument();
    expect(api.calls(END)).toHaveLength(0);
    await user.click(within(dialog).getByRole("button", { name: "End link" }));

    await waitFor(() =>
      expect(screen.queryByRole("row", { name: /^Plan/ })).not.toBeInTheDocument(),
    );
    expect(await row(/^Untitled/)).toBeInTheDocument();
    expect(api.calls(END)).toEqual([
      {
        path: { workspace_id, link_id: testId("PublicLinkId", 1) },
        query: {},
        body: null,
      },
    ]);
  });

  it("names an untitled page as this page, and a link without a name as that", async () => {
    const { user } = serve(listed([budget]));
    renderApp(path);
    await user.click(
      within(await row(/^Untitled/)).getByRole("button", {
        name: "Actions for the public link without a name of this page",
      }),
    );
    await user.click(await screen.findByRole("menuitem", { name: "End link…" }));
    const name = "End the public link without a name of this page?";
    expect(await screen.findByRole("alertdialog", { name })).toBeInTheDocument();
  });

  it("says why when the reader is no admin any more, and keeps the row", async () => {
    const { user } = serve(listed([plan]), { [END]: () => apiFailure("forbidden") });
    renderApp(path);
    const dialog = await menu(user);
    await user.click(within(dialog).getByRole("button", { name: "End link" }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "You did not end the public link “Press” of “Plan”. Only an admin of the workspace can end a link from here, and you are none any more.",
    );
    expect(screen.getByRole("row", { name: /^Plan/, hidden: true })).toBeInTheDocument();
  });

  it("ends a link of a page that the admin cannot open, and says no more about that page", async () => {
    const { api, user, change } = serve(listed([diary]), {
      [END]: () => {
        change(listed([]));
        return null;
      },
    });
    renderApp(path);
    await user.click(
      within(await row(/^A page you cannot open/)).getByRole("button", {
        name: "Actions for this public link of a page you cannot open",
      }),
    );
    await user.click(await screen.findByRole("menuitem", { name: "End link…" }));
    const name = "End this public link of a page you cannot open?";
    const dialog = await screen.findByRole("alertdialog", { name });
    await user.click(within(dialog).getByRole("button", { name: "End link" }));
    expect(await screen.findByText("No public links")).toBeInTheDocument();
    expect(api.calls(END)[0]?.path).toEqual({ workspace_id, link_id: diary.link.id });
  });

  it("changes nothing after Cancel", async () => {
    const { api, user } = serve(listed([plan]));
    renderApp(path);
    const dialog = await menu(user);
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(await row(/^Plan/)).toBeInTheDocument();
    expect(api.calls(END)).toHaveLength(0);
  });
});

describe("allowing public links in a workspace", () => {
  it("asks before it turns them off, says how many links end, and shows what the server says then", async () => {
    const { api, user, change } = serve(listed([plan, budget]), {
      [SWITCH]: () => {
        change(listed([], { allowed: "off_in_workspace" }));
        return null;
      },
    });
    renderApp(path);
    await user.click(await allow());
    const dialog = await screen.findByRole("alertdialog", {
      name: "Turn public links off in Family?",
    });
    expect(dialog).toHaveTextContent(
      "Every public link of Family ends at once: 2. This cannot be undone: turning public links on again brings none of them back, and a new link has a new address.",
    );
    expect(api.calls(SWITCH)).toHaveLength(0);
    await user.click(within(dialog).getByRole("button", { name: "Turn off and end all links" }));

    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(await allow()).not.toBeChecked();
    expect(await screen.findByText("No public links")).toBeInTheDocument();
    expect(api.calls(SWITCH)).toEqual([
      { path: { workspace_id }, query: {}, body: { public_links: "off" } },
    ]);
  });

  it("says that there are more links than are listed", async () => {
    const { user } = serve(listed([plan], { next: plan.link.id }));
    renderApp(path);
    await user.click(await allow());
    expect(await screen.findByRole("alertdialog")).toHaveTextContent(
      "Every public link of Family ends at once: the 1 below and those after them.",
    );
  });

  it("stays on after Cancel, and when the server refuses", async () => {
    const { api, user } = serve(listed([plan]), { [SWITCH]: () => apiFailure("forbidden") });
    renderApp(path);
    await user.click(await allow());
    const first = await screen.findByRole("alertdialog");
    await user.click(within(first).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(api.calls(SWITCH)).toHaveLength(0);
    expect(await allow()).toBeChecked();

    await user.click(await allow());
    const second = await screen.findByRole("alertdialog");
    await user.click(within(second).getByRole("button", { name: "Turn off and end all links" }));
    expect(await within(second).findByRole("alert")).toHaveTextContent(
      "Public links are still turned on, and no link has ended.",
    );
    expect(screen.getByRole("switch", { name: "Allow public links", hidden: true })).toBeChecked();
    expect(screen.getByRole("row", { name: /^Plan/, hidden: true })).toBeInTheDocument();
  });

  it("turns them on without a question, and brings no link back", async () => {
    const { api, user, change } = serve(listed([], { allowed: "off_in_workspace" }), {
      [SWITCH]: () => {
        change(listed([]));
        return null;
      },
    });
    renderApp(path);
    expect(await allow()).not.toBeChecked();
    await user.click(await allow());
    await waitFor(() =>
      expect(screen.getByRole("switch", { name: "Allow public links" })).toBeChecked(),
    );
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
    expect(api.calls(SWITCH)[0]?.body).toEqual({ public_links: "on" });
    expect(screen.getByText("No public links")).toBeInTheDocument();
  });

  it("says why they stay off when the server refuses to turn them on", async () => {
    const { user } = serve(listed([], { allowed: "off_in_workspace" }), {
      [SWITCH]: () => apiFailure("forbidden"),
    });
    renderApp(path);
    await user.click(await allow());
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Public links are still turned off.",
    );
    expect(await allow()).not.toBeChecked();
  });

  it("has no switch where the server has them turned off, and says who can change that", async () => {
    serve(listed([], { allowed: "off_on_server" }));
    renderApp(path);
    expect(
      await screen.findByText(
        "Public links are turned off on this server. Whoever runs it can turn them on.",
      ),
    ).toBeInTheDocument();
    expect(screen.queryByRole("switch")).not.toBeInTheDocument();
  });
});
