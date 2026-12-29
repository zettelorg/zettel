import { afterEach, describe, expect, it, vi } from "vitest";

import type { FromWorker, ToWorker } from "./port";
import { serve } from "./serve";

/** A worker's own side as the test has it: what the page sends, and what the worker said. */
function inside() {
  const said: FromWorker<string>[] = [];
  let hear: (event: { data: ToWorker<string> }) => void = () => undefined;
  vi.stubGlobal("self", {
    addEventListener: (_kind: string, on: typeof hear) => {
      hear = on;
    },
    postMessage: (message: FromWorker<string>) => {
      said.push(message);
    },
  });
  return { said, send: (data: ToWorker<string>) => hear({ data }) };
}

/** Lets what a promise was answered with reach whoever waits for it. */
const settle = () => new Promise<void>((done) => queueMicrotask(done));

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("a worker that takes work in turns", () => {
  it("says that it has a piece of work before it does it, and then what came of it", async () => {
    const { said, send } = inside();
    serve((wanted: string) => {
      // The page knows by now that the worker has the work.
      expect(said).toEqual([{ is: "begun" }]);
      return wanted.toUpperCase();
    });
    send({ is: "work", wanted: "one" });
    await settle();
    await settle();
    expect(said).toEqual([{ is: "begun" }, { is: "done", done: "ONE" }]);
  });

  it("says that it is there while it waits for something, as for a file of its own", async () => {
    const { said, send } = inside();
    let come: (done: string) => void = () => undefined;
    serve(
      () =>
        new Promise<string>((arrived) => {
          come = arrived;
        }),
    );
    send({ is: "work", wanted: "one" });
    await settle();
    send({ is: "ping" });
    expect(said).toEqual([{ is: "begun" }, { is: "here" }]);
    come("made");
    await settle();
    await settle();
    expect(said).toEqual([{ is: "begun" }, { is: "here" }, { is: "done", done: "made" }]);
  });
});
