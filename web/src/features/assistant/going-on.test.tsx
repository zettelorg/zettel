import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { testId } from "@/test/ids";
import { settle } from "@/test/rest";
import { openApp } from "@/test/workspace";

import { answered, aTalk, aTurn, now, paragraph } from "./testing";
import {
  ASK,
  BEGIN,
  DELETE,
  FOLLOW,
  STOP,
  READ,
  conversations,
  field,
  open,
  server,
} from "./testing-server";

const again = async (user: Awaited<ReturnType<typeof open>>["user"]) => {
  await user.click(screen.getByRole("button", { name: "Ask the assistant" }));
  return within(await screen.findByRole("complementary", { name: "Assistant" }));
};

describe("a question that is being answered", () => {
  const ask = async (more: MockHandlers = {}) => {
    server.states = [aTurn(1, { answer: [paragraph("On the")] })];
    const app = await open(more);
    await app.user.type(await app.panel.findByRole("textbox", field), "Rent?{Enter}");
    await app.panel.findByText("On the");
    return app;
  };
  const isFollowed = async (api: Awaited<ReturnType<typeof open>>["api"]) => {
    const before = api.calls(FOLLOW).length;
    await waitFor(() => expect(api.calls(FOLLOW).length).toBeGreaterThan(before + 1));
  };

  it("goes on when somebody leaves its conversation, and gives the field back when it ends", async () => {
    const { panel, user, api } = await ask();
    await user.click(panel.getByRole("button", { name: "New conversation" }));
    await isFollowed(api);
    expect(panel.getByText(/Another question is being answered/)).toBeInTheDocument();
    expect(panel.getByRole("button", { name: "Stop" })).toBeInTheDocument();
    await user.click(panel.getByRole("button", { name: "Earlier conversations" }));
    await isFollowed(api);
    await user.click(panel.getByRole("button", { name: "New conversation" }));
    await user.click(panel.getByRole("button", { name: "Show the question" }));
    expect(await panel.findByText("On the")).toBeInTheDocument();

    await user.click(panel.getByRole("button", { name: "New conversation" }));
    server.states = [answered(1)];
    expect(await panel.findByRole("button", { name: "Ask" })).toBeInTheDocument();
    expect(panel.queryByText(/Another question/)).not.toBeInTheDocument();
    const calls = api.calls(FOLLOW).length;
    await user.type(panel.getByRole("textbox", field), "And?");
    expect(api.calls(FOLLOW)).toHaveLength(calls);
  });

  it("ends with its conversation, and the next one can be asked", async () => {
    const { panel, user, api } = await ask({
      [DELETE]: () => {
        server.talks = [];
        return null;
      },
    });
    await user.click(panel.getByRole("button", { name: "Earlier conversations" }));
    await user.click(await panel.findByRole("button", { name: "Actions for “Rent?”" }));
    await user.click(await screen.findByRole("menuitem", { name: "Delete…" }));
    const question = within(await screen.findByRole("alertdialog"));
    await user.click(question.getByRole("button", { name: "Delete" }));
    await panel.findByText("No conversations yet");
    await user.click(panel.getByRole("button", { name: "New conversation" }));
    expect(panel.getByRole("button", { name: "Ask" })).toBeInTheDocument();
    expect(api.calls(DELETE)).toHaveLength(1);
  });

  it("is over when its conversation was deleted in another tab, and nobody asks for it any more", async () => {
    let isThere = true;
    const { panel, api } = await ask({
      [FOLLOW]: () =>
        isThere ? now(aTurn(1, { answer: [paragraph("On the")] }), 2) : apiFailure("not_found"),
      [READ]: () =>
        isThere
          ? { conversation: aTalk(1, "Rent?"), items: server.turns, next: null }
          : apiFailure("not_found"),
    });
    isThere = false;
    expect(await panel.findByText("This conversation was deleted.")).toBeInTheDocument();
    expect(panel.getByRole("button", { name: "Ask" })).toBeInTheDocument();
    const calls = api.calls(FOLLOW).length;
    await new Promise((later) => {
      requestAnimationFrame(later);
    });
    expect(api.calls(FOLLOW)).toHaveLength(calls);
  });

  it("is taken up again when the tab is loaded anew, before anybody opens the panel", async () => {
    const { unmount } = await ask();
    unmount();
    const { user, api } = await openApp({ pages: [], more: conversations });
    await isFollowed(api);
    const panel = await again(user);
    expect(await panel.findByText("On the")).toBeInTheDocument();
    server.states = [answered(1)];
    expect(await panel.findByText(/On the third\./)).toBeInTheDocument();
    expect(await panel.findByRole("button", { name: "Ask" })).toBeInTheDocument();
  });

  it("says beside the button that it did not stop, once, and not to the next question or another conversation", async () => {
    const words = "The server is away";
    const { panel, user, api } = await ask({
      [STOP]: () => apiFailure("conflict", { message: words }),
    });
    const said = () => screen.queryAllByText(words);
    await user.click(panel.getByRole("button", { name: "Stop" }));
    expect(await panel.findByText(words)).toBeInTheDocument();
    // Nor is it said in a toast, which comes a moment later.
    await settle();
    expect(said()).toHaveLength(1);
    await user.click(panel.getByRole("button", { name: "New conversation" }));
    expect(said()).toHaveLength(0);
    await user.click(panel.getByRole("button", { name: "Show the question" }));

    server.states = [answered(1)];
    await user.type(panel.getByRole("textbox", field), "And?");
    await panel.findByRole("button", { name: "Ask" });
    expect(said()).toHaveLength(0);
    server.states = [aTurn(2, { question: "And?" })];
    await user.click(panel.getByRole("button", { name: "Ask" }));
    await panel.findByRole("button", { name: "Stop" });
    expect(said()).toHaveLength(0);
    expect(api.calls(STOP)).toHaveLength(1);
  });

  it("is taken up from another tab, and can be stopped here", async () => {
    server.talks = [aTalk(1, "Rent?")];
    server.turns = [aTurn(1)];
    server.states = [aTurn(1, { answer: [paragraph("On the")] })];
    server.running = {
      conversation_id: testId("AiConversationId", 1),
      turn_id: testId("AiTurnId", 1),
    };
    const { panel, user } = await open();
    await user.click(await panel.findByRole("button", { name: "Show the question" }));
    expect(await panel.findByText("On the")).toBeInTheDocument();
    await user.click(panel.getByRole("button", { name: "Stop" }));
    expect(await panel.findByText("Stopped.")).toBeInTheDocument();
    // The list still says that it is running, and is late.
    expect(await panel.findByRole("button", { name: "Ask" })).toBeInTheDocument();
  });
});

it("reads the conversation again after a refusal, so that the next try is about its last question", async () => {
  server.talks = [aTalk(1, "Rent?")];
  const busy = { state: { state: "failed", why: "busy" } } as const;
  server.turns = [aTurn(1, busy)];
  const { panel, user, api } = await open({
    [ASK]: ({ body }) =>
      body.instead_of === server.turns[0]?.id ? now(aTurn(3), 1) : apiFailure("conflict"),
  });
  await user.click(await panel.findByRole("button", { name: "Earlier conversations" }));
  await user.click(await panel.findByRole("button", { name: /^Rent/ }));
  const retry = await panel.findByRole("button", { name: "Try again" });
  // Somebody has asked again in another tab.
  server.turns = [aTurn(2, { ...busy, question: "Rent of the flat?" }), ...server.turns];
  await user.click(retry);
  expect(await panel.findByText("Rent of the flat?")).toBeInTheDocument();
  server.states = [answered(3)];
  await user.click(panel.getByRole("button", { name: "Try again" }));
  await waitFor(() => expect(api.calls(ASK)).toHaveLength(2));
  expect(api.calls(ASK)[1]?.body).toMatchObject({ instead_of: testId("AiTurnId", 2) });
});

it("leaves the focus where it went while the first question was on its way", async () => {
  let take: (() => void) | undefined;
  const taken = new Promise<void>((resolve) => {
    take = resolve;
  });
  const { panel, user } = await open({
    [BEGIN]: async ({ body }) => {
      await taken;
      const talk = aTalk(1, body.title);
      server.talks = [talk];
      return talk;
    },
  });
  server.states = [answered(1)];
  await user.type(await panel.findByRole("textbox", field), "Rent?{Enter}");
  const home = screen.getByRole("link", { name: "Home" });
  home.focus();
  take?.();
  expect(await panel.findByText(/On the third\./)).toBeInTheDocument();
  expect(home).toHaveFocus();
});

it("keeps what was in view when older questions come before it", async () => {
  // A question is 100 high, and there is no layout here to say so.
  const height = vi
    .spyOn(HTMLElement.prototype, "scrollHeight", "get")
    .mockImplementation(function (this: HTMLElement) {
      return this.querySelectorAll("[aria-busy]").length * 100;
    });
  server.talks = [aTalk(1, "Rent?")];
  const { panel, user } = await open({
    [READ]: ({ query }) => {
      const isFirst = query["after"] == null;
      const items = isFirst ? [answered(9), answered(8)] : [answered(7), answered(6), answered(5)];
      const next = isFirst ? testId("AiTurnId", 8) : null;
      return { conversation: aTalk(1, "Rent?"), items, next };
    },
  });
  await user.click(await panel.findByRole("button", { name: "Earlier conversations" }));
  await user.click(await panel.findByRole("button", { name: /^Rent/ }));
  const more = await panel.findByRole("button", { name: "Show earlier questions" });
  const box = panel.getByRole("group", { name: "The conversation" });
  expect(box.scrollTop).toBe(200);
  box.scrollTop = 0;
  await user.click(more);
  await waitFor(() => expect(box.scrollHeight).toBe(500));
  expect(box.scrollTop).toBe(300);
  // The button is gone with the last of them, and the keyboard is still in the conversation.
  await waitFor(() => expect(box).toHaveFocus());
  height.mockRestore();
});

describe("what became of a question", () => {
  const words = "You ask too much";
  const refuses: MockHandlers = {
    [ASK]: () => apiFailure("conflict", { message: words }),
  };

  it("is said in the conversation that it began, and not in a new one", async () => {
    const { panel, user } = await open(refuses);
    await user.type(await panel.findByRole("textbox", field), "Rent?{Enter}");
    expect(await panel.findByText(words)).toBeInTheDocument();
    await user.click(panel.getByRole("button", { name: "New conversation" }));
    expect(panel.queryByText(words)).not.toBeInTheDocument();
  });

  it("is shown on its way in its own conversation alone, and no other goes meanwhile", async () => {
    const answer = deferred();
    server.talks = [aTalk(1, "Rent?")];
    server.turns = [aTurn(1, { state: { state: "failed", why: "busy" } })];
    const { panel, user, api } = await open({
      [ASK]: async () => {
        await answer.promise;
        return apiFailure("conflict", { message: words });
      },
    });
    await user.click(await panel.findByRole("button", { name: "Earlier conversations" }));
    await user.click(await panel.findByRole("button", { name: /^Rent/ }));
    await panel.findByRole("button", { name: "Try again" });
    await user.type(panel.getByRole("textbox", field), "And the water?{Enter}");
    const onItsWay = () =>
      panel.queryAllByRole("listitem").filter((it) => it.textContent.includes("And the water?"));
    await waitFor(() => expect(onItsWay()).toHaveLength(1));

    await user.click(panel.getByRole("button", { name: "New conversation" }));
    expect(onItsWay()).toHaveLength(0);
    await user.type(panel.getByRole("textbox", field), "{Enter}");
    answer.resolve();
    await settle();
    expect(panel.queryByText(words)).not.toBeInTheDocument();
    expect(api.calls(ASK)).toHaveLength(1);
  });
});
