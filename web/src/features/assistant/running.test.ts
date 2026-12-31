import { describe, expect, it } from "vitest";

import { testId } from "@/test/ids";

import { begun, ended, endedWith, type Answering, type Running } from "./running";

const running = (workspace: number, talk: number, turn: number): Running => ({
  workspace_id: testId("WorkspaceId", workspace),
  conversation_id: testId("AiConversationId", talk),
  turn_id: testId("AiTurnId", turn),
});

const nothing: Answering = { now: [], over: new Set() };

describe("what is being answered", () => {
  it("is one question in each workspace", () => {
    const [first, elsewhere, next] = [running(1, 1, 1), running(2, 2, 2), running(1, 3, 3)];
    const both = begun(begun(nothing, first), elsewhere);
    expect(both.now).toEqual([first, elsewhere]);
    expect(begun(both, first)).toBe(both);
    expect(begun(both, next).now).toEqual([elsewhere, next]);
  });

  it("ends once: whoever says later that it is running is late", () => {
    const one = running(1, 1, 1);
    const over = ended(begun(nothing, one), one.turn_id);
    expect(over.now).toEqual([]);
    expect(begun(over, one).now).toEqual([]);
    // The one that another took the place of has ended as well.
    const replaced = begun(begun(nothing, one), running(1, 1, 2));
    expect(begun(ended(replaced, testId("AiTurnId", 2)), one).now).toEqual([]);
  });

  it("goes with its conversation", () => {
    const [one, other] = [running(1, 1, 1), running(2, 2, 2)];
    const both = begun(begun(nothing, one), other);
    expect(endedWith(both, one.conversation_id).now).toEqual([other]);
    expect(endedWith(both, testId("AiConversationId", 9))).toEqual(both);
  });
});
