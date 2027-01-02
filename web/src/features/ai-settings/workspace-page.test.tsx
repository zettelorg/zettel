import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { AiStanding, MeaningInfo, Space, WorkspaceRole } from "@/api/types";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";
import { testId, testTime } from "@/test/ids";
import { listOf } from "@/test/lists";
import { aSpace } from "@/test/pages";
import { aWorkspace, signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";
import { mockSockets, workspaceSockets } from "@/test/socket-mock";

import { cloud, home, theSettings } from "./testing";
import { whose } from "./words";

const SPACES = "GET /api/workspaces/{workspace_id}/spaces";
const STANDING = "GET /api/workspaces/{workspace_id}/assistant";
const AGREE = "PUT /api/workspaces/{workspace_id}/assistant/agreement";
const SETTINGS = "GET /api/workspaces/{workspace_id}/assistant/settings";
const SWITCH = "PUT /api/workspaces/{workspace_id}/assistant/settings";
const OPEN = "PUT /api/workspaces/{workspace_id}/spaces/{space_id}/assistant";
const OFF: AiStanding = { state: "off", why: "not_chosen" };
const on = (agreement: Extract<AiStanding, { state: "on" }>["agreement"]): AiStanding => ({
  state: "on",
  model: "large",
  destination: cloud,
  agreement,
});

const team = aSpace(1, { name: "Engineering", level: "full" });
const mine = aSpace(2, {
  name: "Ana",
  level: "full",
  kind: { kind: "private", owner: testId("UserId", 1) },
  assistant: "closed",
});
const others = aSpace(3, { name: "Kitchen", level: "edit" });
/** Of somebody who has left: whoever took it over may do everything else with it. */
const leftBehind = aSpace(4, {
  name: "Cy",
  level: "full",
  kind: { kind: "private", owner: null },
  assistant: "closed",
});

function open(role: WorkspaceRole, handlers: MockHandlers = {}, spaces: readonly Space[] = [team]) {
  const api = mockApi({
    "GET /api/session": () => signedIn({ workspaces: [aWorkspace({ role })] }),
    [SPACES]: () => listOf([...spaces]),
    [STANDING]: () => OFF,
    [SETTINGS]: () => theSettings(),
    ...handlers,
  });
  return { api, user: userEvent.setup(), ...renderApp("/w/family/settings/assistant") };
}

const row = (name: string) => screen.findByRole("row", { name: new RegExp(`^${name}`) });

describe("the assistant of a workspace", () => {
  it("is in no menu where the server has no AI, and its page says so", async () => {
    const workspaces = [aWorkspace({ role: "owner" })];
    open("owner", { "GET /api/session": () => signedIn({ workspaces, ai: "off" }) });
    expect(await screen.findByText(/has turned every AI feature off/)).toBeInTheDocument();
    expect(screen.queryByRole("combobox", { name: "Model" })).not.toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "Assistant" })).not.toBeInTheDocument();
  });

  it("shows an admin what would be open before it is switched on", async () => {
    const sent: unknown[] = [];
    const { user } = open(
      "admin",
      {
        [SWITCH]: ({ body }) => {
          sent.push(body);
          return null;
        },
      },
      [team, mine],
    );
    await user.click(await screen.findByRole("combobox", { name: "Model" }));
    expect(screen.getByRole("option", { name: /^small/ })).toHaveAttribute("aria-disabled", "true");
    await user.click(screen.getByRole("option", { name: /^large/ }));
    await user.click(screen.getByRole("button", { name: "Switch on…" }));

    const question = await screen.findByRole("alertdialog");
    expect(sent).toEqual([]);
    expect(question).toHaveTextContent("api.example.org");
    const read = within(question).getByRole("list", { name: "It may read these spaces" });
    expect(read).toHaveTextContent("Engineering");
    const closed = within(question).getByRole("list", { name: "These stay closed" });
    expect(closed).toHaveTextContent("Ana");
    expect(question).toHaveTextContent("can have more spaces than you can open");
    await user.click(within(question).getByRole("button", { name: "Switch on" }));
    const connection_id = testId("AiConnectionId", 1);
    await waitFor(() => expect(sent).toEqual([{ choice: { connection_id, model: "large" } }]));
  });

  it("tells an admin whom to ask when there is nothing to choose", async () => {
    open("owner", { [SETTINGS]: () => theSettings({ offers: [] }) });
    const note = await screen.findByRole("note", { name: "There is no language model to choose" });
    expect(note).toHaveTextContent("The admins of this server decide");
  });

  it("asks a member before anything of theirs is sent, and says where to", async () => {
    const sent: unknown[] = [];
    let standing = on({ state: "missing" });
    const { user } = open("member", {
      [STANDING]: () => standing,
      [AGREE]: ({ body }) => {
        sent.push(body);
        standing = on({ state: "given", at: testTime("2026-12-27T10:00:00Z") });
        return null;
      },
    });
    const agreement = await screen.findByRole("region", { name: "Your agreement" });
    expect(agreement).toHaveTextContent("Until you agree, nothing of yours goes there for that.");
    expect(screen.queryByRole("region", { name: "In this workspace" })).not.toBeInTheDocument();
    await user.click(within(agreement).getByRole("button", { name: "I agree" }));
    expect(await within(agreement).findByRole("button", { name: "Take it back" })).toBeVisible();
    expect(sent).toEqual([{ origin: cloud.origin }]);
  });

  it("shows what an admin of the server changed as soon as the workspace is told", async () => {
    const sockets = mockSockets();
    let standing = on({ state: "given", at: testTime("2026-12-27T10:00:00Z") });
    const { api } = open("member", { [STANDING]: () => standing });
    const agreement = await screen.findByRole("region", { name: "Your agreement" });
    expect(agreement).toHaveTextContent("api.example.org");
    expect(within(agreement).getByRole("button", { name: "Take it back" })).toBeVisible();
    const told = () => {
      const [socket] = workspaceSockets(sockets);
      if (socket === undefined) throw new Error("nobody listens to the workspace");
      act(() => socket.deliver({ type: "workspace_changed" }));
    };

    // The connection has another address: nothing of theirs goes there before they agree again.
    standing = { state: "on", model: "large", destination: home, agreement: { state: "missing" } };
    told();
    const asked = await screen.findByRole("button", { name: "I agree" });
    expect(screen.getByRole("region", { name: "Your agreement" })).toHaveTextContent(
      "192.168.1.20",
    );
    expect(asked).toBeVisible();
    expect(screen.queryByRole("button", { name: "Take it back" })).not.toBeInTheDocument();

    // And then the connection is gone.
    standing = OFF;
    told();
    const off = await screen.findByRole("region", { name: "In this workspace" });
    expect(off).toHaveTextContent("The assistant is off");
    expect(screen.queryByRole("region", { name: "Your agreement" })).not.toBeInTheDocument();
    expect(api.calls(STANDING)).toHaveLength(3);
  });

  it("is not for guests, whom it asks nothing", async () => {
    const { api } = open("guest");
    expect(await screen.findByText("Guests of Family cannot use the assistant.")).toBeVisible();
    expect(api.calls(STANDING)).toHaveLength(0);
  });
});

describe("the spaces it may read", () => {
  it("lets somebody decide only about what is theirs to decide", async () => {
    open("member", {}, [team, others, mine, leftBehind]);
    expect(within(await row("Engineering")).getByRole("button")).toHaveAccessibleName(
      "Close Engineering",
    );
    expect(within(await row("Ana")).getByRole("button")).toHaveAccessibleName("Open Ana");
    expect(within(await row("Kitchen")).queryByRole("button")).not.toBeInTheDocument();
    expect(within(await row("Cy")).queryByRole("button")).not.toBeInTheDocument();
  });

  it("asks before a private space is opened, and says that the provider keeps what it got", async () => {
    const sent: unknown[] = [];
    let now = mine;
    const { user } = open("member", {
      [SPACES]: () => listOf([now]),
      [OPEN]: ({ body }) => {
        sent.push(body);
        now = { ...mine, assistant: "open" };
        return now;
      },
    });
    await user.click(await screen.findByRole("button", { name: "Open Ana" }));
    const question = await screen.findByRole("alertdialog");
    expect(question).toHaveTextContent("what was sent before stays with the provider");
    // A page of it that is shared with somebody is theirs to ask about, too.
    expect(question).toHaveTextContent(
      "A page of this space that you have shared with somebody is read for them as well",
    );
    expect(question).not.toHaveTextContent("for nobody else");
    await user.click(within(question).getByRole("button", { name: "Open to the assistant" }));
    expect(await screen.findByRole("button", { name: "Close Ana" })).toBeInTheDocument();
    expect(sent).toEqual([{ assistant: "open" }]);
  });

  it("says where the pages go at once if a model of somebody else reads them for search", async () => {
    const { user } = open("member", {
      [SPACES]: () => listOf([mine, team]),
      "GET /api/workspaces/{workspace_id}/search/meaning": () => ({
        read_by: "another_computer",
        destination: cloud,
        model: "bge-m3",
      }),
    });
    await waitFor(async () =>
      expect(await row("Ana")).toHaveTextContent("Search finds words only"),
    );
    expect(await row("Engineering")).not.toHaveTextContent("words only");
    await user.click(screen.getByRole("button", { name: "Open Ana" }));
    expect(await screen.findByRole("alertdialog")).toHaveTextContent(
      "The text of all its pages also goes to api.example.org at once",
    );
  });

  it("asks where the pages go at the moment when somebody opens a space, and says if nobody knows", async () => {
    let answer: MeaningInfo | null = { read_by: "this_server" };
    const { user } = open("member", {
      [SPACES]: () => listOf([mine]),
      "GET /api/workspaces/{workspace_id}/search/meaning": () =>
        answer ?? apiFailure("unavailable"),
    });
    const button = await screen.findByRole("button", { name: "Open Ana" });
    // An admin of the server has chosen a model since the page was drawn.
    answer = { read_by: "another_computer", destination: cloud, model: "bge-m3" };
    await user.click(button);
    let question = await screen.findByRole("alertdialog");
    expect(question).toHaveTextContent("also goes to api.example.org at once");
    await user.click(within(question).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());

    answer = null;
    await user.click(screen.getByRole("button", { name: "Open Ana" }));
    question = await screen.findByRole("alertdialog");
    expect(question).toHaveTextContent("could not be found out");
  });

  it("says at once when the pages go to another place for search", async () => {
    const sockets = mockSockets();
    let meaning: MeaningInfo = { read_by: "this_server" };
    open("member", {
      [SPACES]: () => listOf([mine]),
      "GET /api/workspaces/{workspace_id}/search/meaning": () => meaning,
    });
    expect(await row("Ana")).not.toHaveTextContent("words only");
    meaning = { read_by: "another_computer", destination: cloud, model: "bge-m3" };
    for (const socket of workspaceSockets(sockets)) {
      act(() => socket.deliver({ type: "workspace_changed" }));
    }
    await waitFor(async () =>
      expect(await row("Ana")).toHaveTextContent("Search finds words only"),
    );
  });

  it("says before a team space is opened that a page is read for whoever can open that page", async () => {
    const closed: Space = { ...team, assistant: "closed" };
    const { user } = open("owner", { [SPACES]: () => listOf([closed]) });
    await user.click(await screen.findByRole("button", { name: "Open Engineering" }));
    const question = await screen.findByRole("alertdialog");
    expect(question).toHaveTextContent("every page of this space that they can open");
    expect(question).toHaveTextContent(
      "A page that only some people can open is read for those people",
    );
  });
});

it("does not say that text stays at home when it goes to a machine there", () => {
  expect(whose(home)).toContain("decides where the text goes from there");
  expect(whose(cloud)).toContain("outside of this server");
});
