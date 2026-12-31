import { screen, within } from "@testing-library/react";
import { beforeEach } from "vitest";

import type { AiConversation, AiRunningTurn, AiTurn, Me } from "@/api/types";
import type { MockHandlers } from "@/test/api-mock";
import { openApp, W } from "@/test/workspace";

import { TALK, TALKS, TURN } from "./queries";
import { aTalk, aTurn, now, ready } from "./testing";

/** A server that answers the panel of the assistant, for its tests. */

export const ASSISTANT = `GET ${W}/assistant` as const;
export const LIST = `GET ${TALKS}` as const;
export const BEGIN = `POST ${TALKS}` as const;
export const READ = `GET ${TALK}` as const;
export const RENAME = `PATCH ${TALK}` as const;
export const DELETE = `DELETE ${TALK}` as const;
export const ASK = `POST ${TALK}/turns` as const;
export const FOLLOW = `GET ${TURN}` as const;
export const STOP = `POST ${TURN}/stop` as const;

/** What the server has. A test says it, and what is asked changes it. */
export const server: {
  talks: AiConversation[];
  /** The questions of the one conversation, the newest first. */
  turns: AiTurn[];
  /** What the one that is running comes to, one state after the other. The last one stays. */
  states: AiTurn[];
  /** What the list says that is being answered. */
  running: AiRunningTurn | null;
} = { talks: [], turns: [], states: [], running: null };

beforeEach(() => {
  Object.assign(server, { talks: [], turns: [], states: [], running: null });
});

export const conversations: MockHandlers = {
  [ASSISTANT]: () => ready,
  [LIST]: () => ({ items: server.talks, next: null, running: server.running }),
  [BEGIN]: ({ body }) => {
    const talk = aTalk(1, body.title);
    server.talks = [talk, ...server.talks];
    return talk;
  },
  [READ]: () => ({
    conversation: server.talks[0] ?? aTalk(1, "Rent"),
    items: server.turns,
    next: null,
  }),
  [ASK]: ({ body }) => {
    const turn = aTurn(server.turns.length + 1, { question: body.question });
    const replaced = (one: AiTurn): AiTurn =>
      one.id === body.instead_of ? { ...one, standing: "replaced" } : one;
    server.turns = [turn, ...server.turns.map(replaced)];
    return now(turn, 1);
  },
  [FOLLOW]: ({ query }) => {
    const [state] = server.states.length > 1 ? server.states.splice(0, 1) : server.states;
    if (state === undefined) throw new Error("nothing is running");
    if (state.state.state !== "running") server.turns = [state, ...server.turns.slice(1)];
    return now(state, Number(query["seen"] ?? 0) + 1);
  },
  [STOP]: () => {
    server.states = server.states.map((turn) => ({ ...turn, state: { state: "stopped" } }));
    return null;
  },
};

export async function open(more: MockHandlers = {}, me: Partial<Me> = {}) {
  const app = await openApp({ pages: [], me, more: { ...conversations, ...more } });
  await app.user.click(await screen.findByRole("button", { name: "Ask the assistant" }));
  const panel = within(await screen.findByRole("complementary", { name: "Assistant" }));
  return { ...app, panel };
}

export const field = { name: "Ask about your pages" };
