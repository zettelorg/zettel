import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { AiStanding, AiTurnState } from "@/api/types";
import { dayHere } from "@/lib/day";
import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { testId, testTime } from "@/test/ids";
import { aWorkspace } from "@/test/people";
import { openApp, W } from "@/test/workspace";

import { answered, aTalk, aTurn, paragraph, ready } from "./testing";
import {
  ASSISTANT,
  ASK,
  BEGIN,
  DELETE,
  FOLLOW,
  RENAME,
  field,
  open,
  server,
} from "./testing-server";

describe("a question", () => {
  it("is asked with Enter, shows its answer as it comes and then the page that it is from", async () => {
    server.states = [
      aTurn(1, { looked_up: [{ at: "search", words: "rent due" }] }),
      aTurn(1, { answer: [paragraph("On the")] }),
      answered(1),
    ];
    const { panel, user, api } = await open();
    const question = await panel.findByRole("textbox", field);
    // The focus is where the question goes, without a step in between.
    await waitFor(() => expect(question).toHaveFocus());
    await user.type(question, "When is the rent due?{Enter}");
    expect(await panel.findByText(/On the third\./)).toBeInTheDocument();
    expect(question).toHaveValue("");
    expect(panel.getByRole("status")).toHaveTextContent("The answer is there.");

    const sources = within(await panel.findByRole("region", { name: "Sources" }));
    const page = sources.getByRole("link", { name: "Rent" });
    expect(page).toHaveAttribute("href", expect.stringContaining("/w/family/p/rent-"));
    expect(panel.getByRole("link", { name: "Source 1: Rent" })).toBeInTheDocument();
    // The conversation is called by its first question, and each state was asked for with the one before.
    expect(api.calls(BEGIN)[0]?.body).toEqual({ title: "When is the rent due?" });
    expect(api.calls(FOLLOW).map(({ query }) => query["seen"])).toEqual(["1", "2", "3"]);
  });

  it("goes on in its conversation, and begins a new line with Shift and Enter", async () => {
    server.states = [answered(1)];
    const { panel, user, api } = await open();
    const question = await panel.findByRole("textbox", field);
    await user.type(question, "One{Shift>}{Enter}{/Shift}two{Enter}");
    await panel.findByText(/On the third\./);
    expect(api.calls(ASK)[0]?.body).toEqual({ question: "One\ntwo", today: dayHere() });
    server.states = [answered(2, { answer: [paragraph("Two months.")] })];
    await user.type(question, "And the deposit?");
    await user.click(panel.getByRole("button", { name: "Ask" }));
    expect(await panel.findByText("Two months.")).toBeInTheDocument();
    expect(api.calls(BEGIN)).toHaveLength(1);
    expect(panel.getAllByRole("listitem").length).toBeGreaterThan(1);
  });

  it("can be stopped, and none is asked meanwhile", async () => {
    server.states = [aTurn(1, { answer: [paragraph("On the")] })];
    const { panel, user, api } = await open();
    await user.type(await panel.findByRole("textbox", field), "Rent?{Enter}");
    await panel.findByText("On the");
    expect(panel.queryByRole("button", { name: "Ask" })).not.toBeInTheDocument();
    await user.type(panel.getByRole("textbox", field), "And?{Enter}");
    expect(api.calls(ASK)).toHaveLength(1);
    await user.click(await panel.findByRole("button", { name: "Stop" }));
    expect(await panel.findByText("Stopped.")).toBeInTheDocument();
    // What came of it stays, and so does what was written meanwhile.
    expect(panel.getByText("On the")).toBeInTheDocument();
    expect(panel.getByRole("textbox", field)).toHaveValue("And?");
  });

  it("goes on being asked about while the panel is closed", async () => {
    server.states = [aTurn(1)];
    const { panel, user, api } = await open();
    await user.type(await panel.findByRole("textbox", field), "Rent?{Enter}");
    await panel.findByRole("button", { name: "Stop" });
    await user.click(panel.getByRole("button", { name: "Close the assistant" }));
    const before = api.calls(FOLLOW).length;
    await waitFor(() => expect(api.calls(FOLLOW).length).toBeGreaterThan(before));
    server.states = [answered(1)];
    await user.click(screen.getByRole("button", { name: "Ask the assistant" }));
    const again = within(await screen.findByRole("complementary", { name: "Assistant" }));
    expect(await again.findByText(/On the third\./)).toBeInTheDocument();
  });

  it("stays in the field when it is refused, with the reason", async () => {
    const { panel, user } = await open({
      [ASK]: () => apiFailure("rate_limited", { retryAfter: 7200 }),
    });
    const question = await panel.findByRole("textbox", field);
    await user.type(question, "Rent?{Enter}");
    expect(await panel.findByRole("alert")).toHaveTextContent("You can ask again in 2 hours.");
    expect(question).toHaveValue("Rent?");
  });
});

/** Each way in which a question ends without an answer, and the words for it. */
const ends: [AiTurnState, RegExp][] = [
  [{ state: "interrupted" }, /The server stopped while it was answering/],
  [{ state: "declined" }, /would not answer this/],
  [{ state: "cut_off" }, /got too long/],
  [
    { state: "over_limit", resets_at: testTime("2026-12-29T00:00:00Z") },
    /used what there is for a day/,
  ],
  [{ state: "failed", why: "busy" }, /too much to do right now/],
  [{ state: "failed", why: "no_credit" }, /has nothing left/],
  [{ state: "failed", why: "limit_too_small" }, /can raise the limit/],
];

describe("a question without a whole answer", () => {
  it.each(ends)("says how it ended and can be asked again: %o", async (state, words) => {
    server.states = [aTurn(1, { question: "Rent?", state })];
    const { panel, user, api } = await open();
    await user.type(await panel.findByRole("textbox", field), "Rent?{Enter}");
    expect(await panel.findByText(words)).toBeInTheDocument();
    server.states = [answered(2)];
    await user.click(panel.getByRole("button", { name: "Try again" }));
    expect(await panel.findByText(/On the third\./)).toBeInTheDocument();
    const again = { question: "Rent?", today: dayHere(), instead_of: testId("AiTurnId", 1) };
    expect(api.calls(ASK).at(-1)?.body).toEqual(again);
    // The one before is not shown twice.
    expect(panel.queryByText(words)).not.toBeInTheDocument();
  });

  it("leads an admin of the server to the connection, and tells others whom to ask", async () => {
    server.states = [aTurn(1, { state: { state: "failed", why: "key_refused" } })];
    const { panel, user } = await open({}, { instance_role: "admin" });
    await user.type(await panel.findByRole("textbox", field), "Rent?{Enter}");
    const way = await panel.findByRole("link", { name: "Check the connection" });
    expect(way).toHaveAttribute("href", "/admin/assistant");
  });
});

describe("where nothing can be asked", () => {
  const off = (why: Extract<AiStanding, { state: "off" }>["why"]): MockHandlers => ({
    [ASSISTANT]: () => ({ state: "off", why }),
  });

  it("says that nothing is connected, and leads an admin of the server there", async () => {
    const { panel } = await open(off("not_offered"));
    expect(await panel.findByText("No language model is connected")).toBeInTheDocument();
    expect(panel.getByText(/Only an admin of this server can connect one/)).toBeInTheDocument();
    expect(panel.queryByRole("textbox", field)).not.toBeInTheDocument();
  });

  it("leads the admin of the server to the connections", async () => {
    const { panel } = await open(off("not_offered"), { instance_role: "admin" });
    const way = await panel.findByRole("link", { name: "Connect one for Family" });
    expect(way).toHaveAttribute("href", "/admin/assistant");
  });

  it("leads an admin of the workspace to its switch", async () => {
    const workspaces = [aWorkspace({ role: "admin" })];
    const { panel } = await open(off("not_chosen"), { workspaces });
    const way = await panel.findByRole("link", { name: "Switch it on for Family" });
    expect(way).toHaveAttribute("href", "/w/family/settings/assistant");
  });

  it("asks first whether the text may go where it goes", async () => {
    let agreement: Extract<AiStanding, { state: "on" }>["agreement"] = { state: "missing" };
    const { panel, user, api } = await open({
      [ASSISTANT]: () => ({ ...ready, agreement }),
      [`PUT ${W}/assistant/agreement`]: () => {
        agreement = { state: "given", at: testTime("2026-12-28T10:00:00Z") };
        return null;
      },
    });
    expect(await panel.findByText("api.example.org")).toBeInTheDocument();
    expect(panel.queryByRole("textbox", field)).not.toBeInTheDocument();
    await user.click(panel.getByRole("button", { name: "I agree" }));
    expect(await panel.findByRole("textbox", field)).toBeInTheDocument();
    expect(api.calls(`PUT ${W}/assistant/agreement`)[0]?.body).toEqual({
      origin: "https://api.example.org",
    });
  });

  it("has no way to it on a server without AI, and none for a guest", async () => {
    const guest = [aWorkspace({ role: "guest" })];
    const app = await openApp({ pages: [], me: { workspaces: guest } });
    await screen.findByRole("link", { name: "Home" });
    expect(screen.queryByRole("button", { name: "Ask the assistant" })).not.toBeInTheDocument();
    app.unmount();
    await openApp({ pages: [], me: { ai: "off" } });
    await screen.findByRole("link", { name: "Home" });
    expect(screen.queryByRole("button", { name: "Ask the assistant" })).not.toBeInTheDocument();
  });
});

describe("the earlier conversations", () => {
  it("are listed, opened, renamed and deleted", async () => {
    server.talks = [aTalk(1, "Rent"), aTalk(2, "Holidays")];
    server.turns = [answered(1)];
    const { panel, user, api } = await open({
      [RENAME]: ({ body }) => {
        const renamed = aTalk(1, body.title);
        server.talks = [renamed, ...server.talks.slice(1)];
        return renamed;
      },
      [DELETE]: ({ path }) => {
        server.talks = server.talks.filter(({ id }) => id !== path.conversation_id);
        return null;
      },
    });
    const list = () => panel.getByRole("button", { name: "Earlier conversations" });
    await user.click(list());
    await user.click(await panel.findByRole("button", { name: /^Rent/ }));
    expect(await panel.findByText(/On the third\./)).toBeInTheDocument();

    await user.click(list());
    await user.click(await panel.findByRole("button", { name: "Actions for “Rent”" }));
    await user.click(await screen.findByRole("menuitem", { name: "Rename…" }));
    const dialog = within(await screen.findByRole("dialog", { name: "Rename the conversation" }));
    const name = dialog.getByRole("textbox", { name: "Name" });
    await user.clear(name);
    await user.type(name, "Rent of the flat{Enter}");
    expect(await panel.findByRole("button", { name: /^Rent of the flat/ })).toBeInTheDocument();

    await user.click(panel.getByRole("button", { name: "Actions for “Rent of the flat”" }));
    await user.click(await screen.findByRole("menuitem", { name: "Delete…" }));
    const question = within(await screen.findByRole("alertdialog"));
    await user.click(question.getByRole("button", { name: "Delete" }));
    await waitFor(() =>
      expect(panel.queryByRole("button", { name: /^Rent of the flat/ })).not.toBeInTheDocument(),
    );
    expect(api.calls(DELETE)).toHaveLength(1);
    // The one that was open is gone, so the field begins a new one.
    await user.click(list());
    expect(await panel.findByText(/Ask something that is in your pages/)).toBeInTheDocument();
  });
});
