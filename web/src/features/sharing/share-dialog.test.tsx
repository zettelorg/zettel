import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { aWorkspace, signedIn } from "@/test/people";
import { testId } from "@/test/ids";

import { ShareButton } from "./ShareButton";
import {
  anEntry,
  ben,
  design,
  general,
  inherited,
  P,
  page_id,
  renderInWorkspace,
  restricted,
  serveSharing,
  W,
} from "./testing";

async function open() {
  const user = userEvent.setup();
  renderInWorkspace(
    <ShareButton page={page_id} isPublic={false} onReachChange={() => undefined} />,
  );
  await user.click(await screen.findByRole("button", { name: "Share" }));
  const dialog = await screen.findByRole("dialog", { name: "Share “Plan”" });
  return { user, dialog };
}

const line = async (name: string) => {
  const list = await screen.findByRole("list", { name: "Who can open this page" });
  const item = within(list)
    .getAllByRole("listitem")
    .find((one) => within(one).queryAllByText(name).length > 0);
  if (item === undefined) throw new Error(`no line for ${name}`);
  return item;
};

describe("who can open a page", () => {
  it("lists everyone with a name, a reason and a level", async () => {
    serveSharing({
      mode: "extended",
      entries: [
        ...inherited.entries,
        anEntry({ kind: "user", user_id: ben }, "Ben", { level: "comment", direct: "comment" }),
        anEntry({ kind: "group", group_id: design }, "Design", {
          level: "view",
          source: { from: "page", page_id: testId("PageId", 9), title: "Roadmap" },
          direct: null,
        }),
        anEntry({ kind: "user", user_id: testId("UserId", 3) }, "Cy", {
          level: "view",
          source: { from: "hidden_page" },
          direct: null,
        }),
      ],
    });
    await open();

    const everyone = await line("Everyone in Family");
    expect(everyone).toHaveTextContent("Inherited from the space “General”");
    expect(within(everyone).getByRole("combobox")).toHaveTextContent("Can edit");

    const me = await line("Ana");
    expect(me).toHaveTextContent("(you)");
    expect(me).toHaveTextContent("Full access");

    expect(await line("Ben")).toHaveTextContent("Added on this page");
    expect(await line("Cy")).toHaveTextContent("Inherited from a page you cannot open");

    const group = await line("Design");
    expect(group).toHaveTextContent("Inherited from the page “Roadmap”");
    expect(group).toHaveTextContent("2 members");
    expect(group).toHaveTextContent("Workspace admins decide who is in this group.");
  });

  it("never shows the server's own words for a level or a reason", async () => {
    serveSharing(restricted);
    const { dialog } = await open();
    await line("Ben");
    expect(dialog).not.toHaveTextContent(
      /this_page|hidden_|only_me|_people|extended|[a-z]+_[a-z]+/,
    );
  });

  it("marks a guest, and offers a guest no more than edit", async () => {
    serveSharing(restricted);
    const { user } = await open();
    const guest = await line("Gus");
    expect(within(guest).getByText("Guest")).toBeInTheDocument();
    await user.click(within(guest).getByRole("combobox", { name: "Access for Gus" }));
    const offered = (await screen.findAllByRole("option")).map((option) => option.textContent);
    expect(offered).toEqual(["Can view", "Can comment", "Can edit", "Remove from this page"]);
  });

  it("offers a member every level", async () => {
    serveSharing(restricted);
    const { user } = await open();
    await user.click(within(await line("Ben")).getByRole("combobox", { name: "Access for Ben" }));
    const offered = (await screen.findAllByRole("option")).map((option) => option.textContent);
    expect(offered).toEqual([
      "Can view",
      "Can comment",
      "Can edit",
      "Full access",
      "Remove from this page",
    ]);
  });

  it("offers somebody who inherits access only as much or more", async () => {
    serveSharing({
      mode: "inherited",
      entries: [
        ...inherited.entries,
        anEntry({ kind: "user", user_id: ben }, "Ben", {
          level: "edit",
          source: { from: "space", space_id: general, name: "General" },
          direct: null,
        }),
      ],
    });
    const { user, dialog } = await open();
    await user.click(within(await line("Ben")).getByRole("combobox", { name: "Access for Ben" }));
    const offered = (await screen.findAllByRole("option")).map((option) => option.textContent);
    expect(offered).toEqual(["Can edit", "Full access"]);
    expect(dialog).toHaveTextContent(
      "Nobody can get less here than they inherit. To give somebody less, restrict this page.",
    );
  });

  it("lets nobody change their own access", async () => {
    serveSharing(restricted);
    await open();
    const me = await line("Ana");
    expect(within(me).queryByRole("combobox")).not.toBeInTheDocument();
    expect(me).toHaveTextContent("Full access");
  });

  it("says in one sentence how the page is shared", async () => {
    serveSharing(restricted);
    const { dialog } = await open();
    expect(
      await within(dialog).findByText(
        "Only the people in this list can open this page. Nothing is inherited.",
      ),
    ).toBeInTheDocument();
  });
});

describe("without full access", () => {
  // What the reader can do is said with the list.
  const readOnly = () =>
    serveSharing({ ...restricted, mine: { level: "edit", source: { from: "everyone" } } });

  it("shows the list and offers no change", async () => {
    readOnly();
    const { dialog } = await open();
    expect(await line("Ben")).toHaveTextContent("Can comment");
    expect(within(dialog).queryByRole("combobox")).not.toBeInTheDocument();
    expect(within(dialog).queryByRole("switch")).not.toBeInTheDocument();
    expect(within(dialog).queryByRole("textbox")).not.toBeInTheDocument();
    expect(dialog).toHaveTextContent(
      "Only people with full access can change who this page is shared with.",
    );
  });

  it("does not ask for the guest invites it may not see", async () => {
    const { api } = readOnly();
    await open();
    await line("Ben");
    expect(api.calls(`GET ${P}/guest-invites`)).toHaveLength(0);
  });
});

describe("when something is not known", () => {
  it("says that the list could not be loaded, and offers nothing that assumes it is empty", async () => {
    const user = userEvent.setup();
    let fail = true;
    const handlers: MockHandlers = {
      [`GET ${P}/access`]: () => (fail ? apiFailure("unavailable") : restricted),
    };
    serveSharing(restricted, handlers);
    renderInWorkspace(
      <ShareButton page={page_id} isPublic={false} onReachChange={() => undefined} />,
    );
    await user.click(await screen.findByRole("button", { name: "Share" }));
    const dialog = await screen.findByRole("dialog");

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      /Could not load who can open this page\./,
    );
    expect(within(dialog).queryByRole("list")).not.toBeInTheDocument();
    expect(within(dialog).queryByRole("switch")).not.toBeInTheDocument();
    expect(within(dialog).queryByRole("textbox")).not.toBeInTheDocument();

    fail = false;
    await user.click(within(dialog).getByRole("button", { name: "Try again" }));
    expect(await line("Ben")).toBeInTheDocument();
  });

  it("does not call a group empty when the groups could not be loaded", async () => {
    serveSharing(restricted, { [`GET ${W}/groups`]: () => apiFailure("unavailable") });
    await open();
    const group = await line("Design");
    expect(group).not.toHaveTextContent(/\d+ members?/);
    expect(group).toHaveTextContent("Workspace admins decide who is in this group.");
  });

  it("says that the page is gone when it is", async () => {
    const user = userEvent.setup();
    serveSharing(restricted, { [`GET ${P}/access`]: () => apiFailure("not_found") });
    renderInWorkspace(
      <ShareButton page={page_id} isPublic={false} onReachChange={() => undefined} />,
    );
    await user.click(await screen.findByRole("button", { name: "Share" }));
    const dialog = await screen.findByRole("dialog");
    expect(
      await within(dialog).findByText("This page was deleted, or it is no longer shared with you."),
    ).toBeInTheDocument();
  });
});

describe("the share button", () => {
  it("is not there for a guest, who can never see who a page is shared with", async () => {
    serveSharing(restricted, {
      "GET /api/session": () => signedIn({ workspaces: [aWorkspace({ role: "guest" })] }),
    });
    renderInWorkspace(
      <>
        <ShareButton page={page_id} isPublic={false} onReachChange={() => undefined} />
        <p>The page</p>
      </>,
    );
    await screen.findByText("The page");
    expect(screen.queryByRole("button", { name: "Share" })).not.toBeInTheDocument();
  });

  it("asks for everything at the same time, and only when it is opened", async () => {
    const { api } = serveSharing(restricted);
    renderInWorkspace(
      <ShareButton page={page_id} isPublic={false} onReachChange={() => undefined} />,
    );
    await screen.findByRole("button", { name: "Share" });
    expect(api.calls(`GET ${P}/access`)).toHaveLength(0);
    await userEvent.setup().click(screen.getByRole("button", { name: "Share" }));
    await line("Ben");
    expect(api.calls(`GET ${P}/access`)).toHaveLength(1);
    expect(api.calls(`GET ${W}/members`)).toHaveLength(1);
    expect(api.calls(`GET ${W}/groups`)).toHaveLength(1);
    expect(api.calls(`GET ${P}`)[0]?.path).toEqual({
      workspace_id: testId("WorkspaceId", 1),
      page_id,
    });
  });
});
