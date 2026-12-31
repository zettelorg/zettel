import { describe, expect, it, vi } from "vitest";

import { ApiError } from "@/api/errors";
import type { PropertyValue } from "@/api/types";
import { testId } from "@/test/ids";

import { cellOf, type Change, type Sending, ValueWrites } from "./writes";

const page = testId("PageId", 1);
const column = testId("PropertyId", 2);
const words = (text: string): PropertyValue => ({ kind: "text", text });
const change = (from: string, to: string): Change => ({
  page,
  column,
  kind: "text",
  base: words(from),
  next: words(to),
});
const refusal = (code: "value_changed" | "forbidden") =>
  new ApiError(409, "no", { code, message: "no such thing", field: null, made: null });

function writes(sending: Partial<Sending> = {}, about = "a") {
  const send = vi.fn<Sending["send"]>(sending.send ?? (() => Promise.resolve()));
  const look = sending.look ?? (() => Promise.resolve(words("theirs")));
  return { send, writes: new ValueWrites(about, { send, look }) };
}

describe("a value that somebody has typed", () => {
  it("is shown at once, and no longer once the server has it", async () => {
    const { writes: here } = writes();
    const sent = here.write(change("a", "b"));
    expect(here.view().pending.get(cellOf(page, column))).toEqual(words("b"));
    await sent;
    expect(here.view()).toEqual({ pending: new Map(), unsaved: [] });
    expect(writes().writes.leftBehind()).toEqual([]);
  });

  it("is said beside what somebody else has written there meanwhile", async () => {
    const { writes: here } = writes({ send: () => Promise.reject(refusal("value_changed")) });
    await here.write(change("a", "mine"));
    expect(here.view().unsaved).toEqual([
      { change: change("a", "mine"), why: { is: "taken", theirs: words("theirs") } },
    ]);
  });

  it.each([
    ["the server refuses it", refusal("forbidden"), { is: "refused", why: "No such thing" }],
    ["no answer comes", new TypeError("fetch failed"), { is: "lost" }],
  ])("is kept when %s, also for whoever comes back", async (_why, error, why) => {
    const { writes: here } = writes({ send: () => Promise.reject(error) });
    await here.write(change("a", "mine"));
    expect(here.view().unsaved).toEqual([{ change: change("a", "mine"), why }]);
    const later = writes().writes;
    expect(later.leftBehind()).toEqual([{ cell: cellOf(page, column), typed: "mine" }]);
    here.drop(change("a", "mine"));
    expect(writes().writes.leftBehind()).toEqual([]);
  });

  it("is kept while it is typed, until it is given up", () => {
    writes().writes.typing(cellOf(page, column), "half a wo");
    expect(writes().writes.leftBehind()).toEqual([
      { cell: cellOf(page, column), typed: "half a wo" },
    ]);
    writes().writes.typing(cellOf(page, column), null);
    expect(writes().writes.leftBehind()).toEqual([]);
  });

  it("is not taken away by the answer to an earlier one, and is sent after it", async () => {
    const order: string[] = [];
    const answers: (() => void)[] = [];
    const { writes: here } = writes({
      send: ({ next }) => {
        order.push(next?.kind === "text" ? next.text : "");
        return new Promise((resolve) => answers.push(resolve));
      },
    });
    const first = here.write(change("a", "b"));
    const second = here.write(change("b", "c"));
    await vi.waitFor(() => expect(order).toEqual(["b"]));
    answers[0]?.();
    await first;
    expect(here.view().pending.get(cellOf(page, column))).toEqual(words("c"));
    await vi.waitFor(() => expect(order).toEqual(["b", "c"]));
    answers[1]?.();
    await second;
    expect(here.view().pending.size).toBe(0);
  });

  it("is not sent when it says what is there already", async () => {
    const { writes: here, send } = writes();
    await here.write(change("a", "a"));
    expect(send).not.toHaveBeenCalled();
  });
});
