import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { AiStanding, Space, WorkspaceRole } from "@/api/types";
import { mockApi, type MockHandlers } from "@/test/api-mock";
import { testId, testTime } from "@/test/ids";
import { aSpace } from "@/test/pages";
import { aWorkspace, signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

import { cloud, home, theSettings } from "./testing";
import { whose } from "./words";

const SPACES = "GET /api/workspaces/{workspace_id}/spaces";
const STANDING = "GET /api/workspaces/{workspace_id}/assistant";
const AGREE = "PUT /api/workspaces/{workspace_id}/assistant/agreement";
const SETTINGS = "GET /api/workspaces/{workspace_id}/assistant/settings";
const SWITCH = "PUT /api/workspaces/{workspace_id}/assistant/settings";
const OPEN = "PUT /api/workspaces/{workspace_id}/spaces/{space_id}/assistant";
const OFF: AiStanding = { state: "off" };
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
    [SPACES]: () => [...spaces],
    [STANDING]: () => OFF,
    [SETTINGS]: () => theSettings(),
    ...handlers,
  });
  return { api, user: userEvent.setup(), ...renderApp("/w/family/settings/assistant") };
}

const row = (name: string) => screen.findByRole("row", { name: new RegExp(`^${name}`) });

describe("the assistant of a workspace", () => {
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
    expect(agreement).toHaveTextContent("Until you agree, nothing of yours goes there.");
    expect(screen.queryByRole("region", { name: "In this workspace" })).not.toBeInTheDocument();
    await user.click(within(agreement).getByRole("button", { name: "I agree" }));
    expect(await within(agreement).findByRole("button", { name: "Take it back" })).toBeVisible();
    expect(sent).toEqual([{ origin: cloud.origin }]);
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
      [SPACES]: () => [now],
      [OPEN]: ({ body }) => {
        sent.push(body);
        now = { ...mine, assistant: "open" };
        return now;
      },
    });
    await user.click(await screen.findByRole("button", { name: "Open Ana" }));
    const question = await screen.findByRole("alertdialog");
    expect(question).toHaveTextContent("what was sent before stays with the provider");
    await user.click(within(question).getByRole("button", { name: "Open to the assistant" }));
    expect(await screen.findByRole("button", { name: "Close Ana" })).toBeInTheDocument();
    expect(sent).toEqual([{ assistant: "open" }]);
  });
});

it("does not say that text stays at home when it goes to a machine there", () => {
  expect(whose(home)).toContain("decides where the text goes from there");
  expect(whose(cloud)).toContain("outside of this server");
});
