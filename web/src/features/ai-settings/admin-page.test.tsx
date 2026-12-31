import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { AiCheck, AiConnection, AiConnectionInput, AiOverview } from "@/api/types";
import { apiFailure, mockApi, type MockHandlers } from "@/test/api-mock";
import { testTime } from "@/test/ids";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

import { readTokens } from "./connection-form";
import { aConnection, aModel, anOverview, running, work } from "./testing";

const OVERVIEW = "GET /api/admin/assistant";
const ADD = "POST /api/admin/assistant/connections";
const CHANGE = "PUT /api/admin/assistant/connections/{connection_id}";
const CHECK = "POST /api/admin/assistant/connections/{connection_id}/check";

function open(overview: AiOverview | (() => AiOverview), handlers: MockHandlers = {}) {
  const api = mockApi({
    "GET /api/session": () => signedIn({ instance_role: "admin" }),
    [OVERVIEW]: typeof overview === "function" ? overview : () => overview,
    ...handlers,
  });
  return { api, user: userEvent.setup(), ...renderApp("/admin/assistant") };
}

const region = (name: string) => screen.findByRole("region", { name });

/** What was sent for a new connection or a changed one. */
function saved(answer: AiConnection) {
  const inputs: AiConnectionInput[] = [];
  const handler = ({ body }: { body: AiConnectionInput }) => {
    inputs.push(body);
    return answer;
  };
  return { inputs, handler };
}

const done = (changes: Partial<Extract<AiCheck, { state: "done" }>>): AiCheck => ({
  state: "done",
  at: testTime("2026-12-27T10:00:00Z"),
  list: { result: "listed", models: [aModel("large"), aModel("small")] },
  model: null,
  ...changes,
});

describe("the server's page about the assistant", () => {
  it("is not there for somebody who is not an admin of the server", async () => {
    mockApi({ "GET /api/session": () => signedIn() });
    renderApp("/admin/assistant");
    expect(await screen.findByRole("heading", { level: 1, name: "Not found" })).toBeInTheDocument();
  });

  it("says that only admins of the server enter an address, and how to keep a key", async () => {
    open(anOverview({ connections: [], secret_key: "missing" }));
    expect(await screen.findByText("No provider is connected")).toBeInTheDocument();
    expect(screen.getByText(/Only admins of this server can enter an address/)).toBeVisible();
    const note = screen.getByRole("note", { name: /cannot keep the key/ });
    expect(note).toHaveTextContent("openssl rand -hex 32");
    expect(note).toHaveTextContent("ZETTEL_SECRET_KEY");
  });

  it("says that all of it is turned off, by which setting, and offers no new connection", async () => {
    const root = signedIn({ instance_role: "admin", ai: "off" });
    open(anOverview(), { "GET /api/session": () => root });
    const note = await screen.findByRole("note", { name: "AI is turned off on this server" });
    expect(note).toHaveTextContent("ZETTEL_AI");
    // What was set up is still there to be seen, and to be deleted.
    expect(await region("Paid")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "New connection" })).not.toBeInTheDocument();
  });

  it("shows no more of a key than its end, and says when it has to be entered again", async () => {
    open(
      anOverview({
        connections: [aConnection(), aConnection({ ...second, key: { state: "unreadable" } })],
      }),
    );
    expect(await region("Paid")).toHaveTextContent("Stored, ends in 6789");
    const broken = await region("At home");
    const note = within(broken).getByRole("note", { name: "Enter the key again" });
    expect(note).toHaveTextContent(
      "after a backup was put back on a server with another secret key",
    );
    expect(note).toHaveTextContent("Nothing else is lost");
    expect(broken).toHaveTextContent("Work");
    expect(await region("Paid")).toHaveTextContent("Every workspace that a server admin made");
  });
});

const second = {
  id: aConnection().id,
  name: "At home",
  reach: { to: "chosen", workspace_ids: [work.id] },
} as const satisfies Partial<AiConnection>;

describe("a new connection", () => {
  it("is added with its key, and asked at once for its models", async () => {
    const added = aConnection({ name: "Claude", models: [] });
    const { inputs, handler } = saved(added);
    const checks: unknown[] = [];
    let overview = anOverview({ connections: [] });
    const { user } = open(() => overview, {
      [ADD]: (sent) => {
        overview = anOverview({ connections: [added] });
        return handler(sent);
      },
      [CHECK]: ({ body }) => {
        checks.push(body);
        overview = anOverview({ connections: [{ ...added, check: running }] });
        return null;
      },
    });

    await user.click(await screen.findByRole("button", { name: "New connection" }));
    const form = await screen.findByRole("dialog", { name: "New connection" });
    expect(within(form).getByLabelText("Address")).toHaveValue("https://api.anthropic.com");
    const key = within(form).getByLabelText("Key");
    // Hidden as a password is, and nothing that the browser is asked to fill in or to keep.
    expect(key).toHaveAttribute("type", "password");
    expect(key).toHaveAttribute("autocomplete", "off");
    await user.type(key, "sk-made-up-0123456789");
    await user.click(within(form).getByRole("button", { name: "Add and check" }));

    await waitFor(() => expect(checks).toEqual([{ model: null }]));
    expect(inputs).toEqual([
      {
        name: "Claude",
        provider: "claude",
        address: "https://api.anthropic.com",
        key: { change: "set", key: "sk-made-up-0123456789" },
        models: [],
        // For nobody, until somebody says for whom.
        reach: { to: "chosen", workspace_ids: [] },
        person_daily_tokens: 300_000,
        workspace_daily_tokens: 3_000_000,
      },
    ]);
    expect(await screen.findByText(/Asking the provider/)).toBeInTheDocument();
    // The key is in no field and nowhere on the page any more.
    expect(document.body.innerHTML).not.toContain("sk-made-up");
  });

  it("has what was typed again when it was closed by a slip, but for the key, which is written down nowhere", async () => {
    const { user } = open(anOverview({ connections: [] }));
    const opened = async () => {
      await user.click(await screen.findByRole("button", { name: "New connection" }));
      return within(await screen.findByRole("dialog", { name: "New connection" }));
    };
    const form = await opened();
    await user.type(form.getByLabelText("Key"), "sk-made-up-0123456789");
    await user.type(form.getByLabelText("Name"), " for work");
    const written = JSON.stringify([
      Object.entries(window.localStorage),
      Object.entries(window.sessionStorage),
    ]);
    expect(written).toContain("Claude for work");
    expect(written).not.toContain("sk-made-up");
    await user.keyboard("{Escape}");
    const again = await opened();
    expect(again.getByLabelText("Name")).toHaveValue("Claude for work");
    expect(again.getByLabelText("Key")).toHaveValue("");
  });

  it("is for chosen workspaces at first, and says what all of them means", async () => {
    const added = aConnection({ name: "Claude", models: [] });
    const { inputs, handler } = saved(added);
    const { user } = open(anOverview({ connections: [] }), { [ADD]: handler, [CHECK]: () => null });
    await user.click(await screen.findByRole("button", { name: "New connection" }));
    const form = await screen.findByRole("dialog", { name: "New connection" });
    const reach = within(form).getByRole("combobox", { name: "Which workspaces may use it" });
    expect(reach).toHaveTextContent("Only those that I choose");
    const list = within(form).getByRole("group", { name: "Workspaces" });
    expect(within(list).getByRole("checkbox", { name: "Family" })).not.toBeChecked();
    // Somebody made this one for themselves.
    const theirs = within(list).getByRole("checkbox", { name: "Work" });
    expect(theirs).toHaveAccessibleDescription("Not made by a server admin");
    expect(within(list).getByRole("checkbox", { name: "Family" })).toHaveAccessibleDescription("");
    await user.click(theirs);

    await user.click(reach);
    await user.click(
      await screen.findByRole("option", { name: "All that a server admin made, also new ones" }),
    );
    expect(within(form).queryByRole("group", { name: "Workspaces" })).not.toBeInTheDocument();
    expect(reach).toHaveAccessibleDescription(
      /somebody else made for themselves is never among them.*only when you choose it by name/,
    );
    await user.click(within(form).getByRole("button", { name: "Add and check" }));
    await waitFor(() => expect(inputs).toHaveLength(1));
    expect(inputs[0]?.reach).toEqual({ to: "made_by_admins" });
  });

  it("asks for no key where the server could not keep it", async () => {
    const { user } = open(anOverview({ connections: [], secret_key: "missing" }));
    await user.click(await screen.findByRole("button", { name: "New connection" }));
    const form = await screen.findByRole("dialog", { name: "New connection" });
    expect(within(form).queryByLabelText("Key")).not.toBeInTheDocument();
    expect(form).toHaveTextContent("until ZETTEL_SECRET_KEY is set");
  });

  it("says at the address what is wrong with it", async () => {
    const { user } = open(anOverview({ connections: [] }), {
      [ADD]: () => apiFailure("bad_request", { field: "address", message: "no provider is there" }),
    });
    await user.click(await screen.findByRole("button", { name: "New connection" }));
    const form = await screen.findByRole("dialog", { name: "New connection" });
    await user.click(within(form).getByRole("button", { name: "Add and check" }));
    await waitFor(() =>
      expect(within(form).getByLabelText("Address")).toHaveAccessibleDescription(
        /No provider is there/,
      ),
    );
  });
});

describe("a connection that is there", () => {
  it("keeps its key when it is changed and none is entered", async () => {
    const { inputs, handler } = saved(aConnection());
    const { user } = open(anOverview(), { [CHANGE]: handler });
    await user.click(within(await region("Paid")).getByRole("button", { name: "Change…" }));
    const form = await screen.findByRole("dialog", { name: "Change Paid" });
    await user.clear(within(form).getByLabelText("Name"));
    await user.type(within(form).getByLabelText("Name"), "Cloud");
    await user.click(within(form).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(inputs).toHaveLength(1));
    expect(inputs[0]).toMatchObject({ name: "Cloud", key: { change: "keep" }, models: ["large"] });
  });

  it("offers the models that the provider listed, and takes a name that it did not", async () => {
    const connection = aConnection({ check: done({}) });
    const { inputs, handler } = saved(connection);
    const { user } = open(anOverview({ connections: [connection] }), { [CHANGE]: handler });
    const paid = await region("Paid");
    expect(paid).toHaveTextContent("It answers, and has 2 models.");
    await user.click(within(paid).getByRole("button", { name: "Choose models…" }));
    const form = await screen.findByRole("dialog", { name: "Models of Paid" });
    expect(within(form).getByRole("checkbox", { name: "large" })).toBeChecked();
    await user.click(within(form).getByRole("checkbox", { name: "small" }));
    await user.type(within(form).getByRole("textbox"), "made-up");
    await user.click(within(form).getByRole("button", { name: "Add this name and save" }));
    await waitFor(() => expect(inputs).toHaveLength(1));
    expect(inputs[0]?.models).toEqual(["large", "small", "made-up"]);
  });

  it("says what a check found out, in words that help", async () => {
    const failure = { why: "key_refused", said: "no such key: (the key)" } as const;
    const forgets = { result: "answered", tools: "no", long_text: "forgotten" } as const;
    let check = done({ list: { result: "failed", failure } });
    const { api, user } = open(() => anOverview({ connections: [aConnection({ check })] }), {
      [CHECK]: () => null,
    });
    const paid = await region("Paid");
    expect(paid).toHaveTextContent("Not working");
    expect(paid).toHaveTextContent("The provider refused the key");
    expect(paid).toHaveTextContent("The provider says: no such key: (the key)");

    check = done({ model: { model: "large", result: forgets } });
    await user.click(within(paid).getByRole("button", { name: "Check large" }));
    expect(
      await within(paid).findByRole("note", { name: "large forgets the beginning of a long text" }),
    ).toHaveTextContent("OLLAMA_CONTEXT_LENGTH");
    expect(within(paid).getByRole("note", { name: /did not use a tool/ })).toBeInTheDocument();
    expect(api.calls(CHECK)).toHaveLength(1);
  });
});

describe("a number of tokens", () => {
  it.each([
    ["300,000", 300_000],
    ["3 000 000", 3_000_000],
    ["0", null],
    ["", null],
    ["-1", null],
    ["many", null],
    ["99999999999", null],
  ])("reads %j as %j", (typed, count) => {
    expect(readTokens(typed)).toBe(count);
  });
});
