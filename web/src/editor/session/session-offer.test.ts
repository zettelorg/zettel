import { describe, expect, it } from "vitest";

import { ben, FakeServer } from "./testing/fake-server";
import { openView } from "./testing/view";

async function opened() {
  const server = new FakeServer();
  const ana = openView(server);
  await server.quiet();
  return { server, ana };
}

describe("the offer for changes that the server does not take, while their page goes on", () => {
  it("shows what is unsent now also when somebody else took the place of the words away", async () => {
    const { server, ana } = await opened();
    const other = openView(server, { who: ben });
    await server.quiet();
    server.refuseNext("not_allowed");
    ana.type(0, 5, " one");
    await server.quiet();
    server.setLevel("view");
    await server.quiet();
    expect(ana.offers.at(-1)).toMatchObject({ text: " one", others: 0 });
    // Ben deletes the line. A reader's page repairs nothing, so her words go with it.
    other.editor.commands.deleteRange({ from: 0, to: 7 });
    await server.quiet();
    expect(ana.lines()).toEqual(["second"]);
    expect(ana.offers.at(-1)).toMatchObject({ why: "refused", text: "", others: 1 });
  });

  it("counts a change without words in the offer too, as soon as it is made", async () => {
    const { server, ana } = await opened();
    server.refuseNext("not_allowed");
    ana.type(0, 5, " one");
    await server.quiet();
    expect(ana.offers.at(-1)).toMatchObject({ text: " one", others: 0 });
    // Letters of the second line, which were stored: nothing to show for it but that it happened.
    ana.editor.commands.deleteRange({ from: 12, to: 14 });
    await server.quiet();
    expect(ana.lines()).toEqual(["first one", "cond"]);
    expect(ana.offers.at(-1)).toMatchObject({ why: "refused", text: " one", others: 1 });
  });
});
