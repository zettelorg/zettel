import { describe, expect, it } from "vitest";

import { ApiError } from "@/api/errors";
import { deferred } from "@/test/deferred";

import { History, ran, type Ran, type Step } from "./history";

const refusal = new ApiError(409, "no", {
  code: "value_changed",
  message: "no",
  field: null,
  made: null,
});
const lost = new TypeError("fetch failed");

/** Something that can be done and undone, and what the server says of it: once each, and then that it is well. */
function step(what: string, ...says: readonly Error[]): Step {
  const answers = [...says];
  const run = (): Promise<Ran> => {
    const error = answers.shift();
    return error === undefined ? Promise.resolve(ran(step(what))) : Promise.reject(error);
  };
  return { what, run };
}

describe("an undo", () => {
  it("waits for what is still on its way, because that is the last thing that was done", async () => {
    const sending = deferred();
    const history = new History(() => sending.promise);
    history.add(step("the first"));
    const at = history.now();
    const undone = history.undo();
    // Whatever goes on by itself has gone on by now.
    for (let turn = 0; turn < 10; turn += 1) await Promise.resolve();
    history.add(step("the last"), at);
    sending.resolve();
    expect(await undone).toEqual({ is: "done", what: "the last" });
  });

  it("is of the last thing that was done, and not of the last one that was answered", async () => {
    const history = new History();
    const [first, second] = [history.now(), history.now()];
    history.add(step("the second"), second);
    history.add(step("the first"), first);
    expect(await history.undo()).toEqual({ is: "done", what: "the second" });
  });

  it("is over when it is done, whatever was done while it was on its way", async () => {
    const answer = deferred();
    const history = new History();
    const again = step("a name");
    history.add({ what: "a name", run: () => answer.promise.then(() => ran(again)) });
    const undone = history.undo();
    for (let turn = 0; turn < 10; turn += 1) await Promise.resolve();
    history.add(step("a number"));
    answer.resolve();
    await undone;
    // Nothing comes again after something new, and what was undone is not undone twice.
    expect(await history.redo()).toEqual({ is: "nothing" });
    expect(await history.undo()).toEqual({ is: "done", what: "a number" });
    expect(await history.undo()).toEqual({ is: "nothing" });
  });

  it("can be tried again when no answer came", async () => {
    const history = new History();
    history.add(step("a name", lost));
    expect(await history.undo()).toEqual({ is: "lost", what: "a name" });
    expect(await history.undo()).toEqual({ is: "done", what: "a name" });
    expect(await history.redo()).toEqual({ is: "done", what: "a name" });
  });

  it("says that nobody knows whether the try before was made", async () => {
    const history = new History();
    history.add(step("a name", lost, refusal));
    await history.undo();
    expect(await history.undo()).toMatchObject({ is: "failed", wasLost: true });
    expect(await history.undo()).toEqual({ is: "nothing" });
  });

  it("is gone when somebody has made something else of it", async () => {
    const history = new History();
    history.add(step("a name", refusal));
    expect(await history.undo()).toMatchObject({ is: "failed", wasLost: false });
    expect(await history.undo()).toEqual({ is: "nothing" });
  });

  it("takes back the one that is asked for, wherever it stands by now", async () => {
    const history = new History();
    const trashed = step("a row");
    history.add(trashed);
    history.add(step("a name"));
    expect(await history.undo(trashed)).toEqual({ is: "done", what: "a row" });
    expect(await history.undo(trashed)).toEqual({ is: "nothing" });
    expect(await history.undo()).toEqual({ is: "done", what: "a name" });
  });
});
