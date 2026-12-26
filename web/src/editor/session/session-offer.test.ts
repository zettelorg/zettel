import { expect, it, vi } from "vitest";

import type * as Machine from "./machine";
import { FakeServer } from "./testing/fake-server";
import { openView } from "./testing/view";

/**
 * A machine that forgets every offer. The table in `machine.test.ts` shows that the real one never
 * does. This shows that the session does not rely on it: the document is given up in one place, and
 * that place offers by itself.
 */
vi.mock("./machine", async (original) => {
  const real = await original<typeof Machine>();
  const step: typeof real.step = (state, event, having) => {
    const next = real.step(state, event, having);
    return { ...next, effects: next.effects.filter((effect) => effect.do !== "offer") };
  };
  return { ...real, step };
});

it.each([4409, 4412, 4403, 4404])(
  "the document is not given up at %i before what is unsent was offered, whoever forgets to ask",
  async (code) => {
    const server = new FakeServer({ autosave: false });
    const ana = openView(server);
    await server.quiet();
    ana.type(0, 5, " mine");
    await server.quiet();
    server.closeAll(code);
    await server.quiet();
    expect(ana.offers.map(({ text }) => text)).toEqual([" mine"]);
  },
);

it("offers nothing when the document that is given up has nothing unsent", async () => {
  const server = new FakeServer();
  const ana = openView(server);
  await server.quiet();
  server.closeAll(4412);
  await server.quiet();
  expect(ana.offers).toEqual([]);
});
