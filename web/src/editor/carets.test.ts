import { describe, expect, it } from "vitest";

import { ben, FakeServer } from "./session/testing/fake-server";
import { openView, type PageView } from "./session/testing/view";

/** Puts the caret of a page view into a line, with the focus in its text, as when somebody types. */
function caretAt(view: PageView, line: number, offset: number): void {
  view.editor.view.focus();
  view.type(line, offset, "");
  view.editor.commands.setTextSelection(view.editor.state.selection.from);
}

async function two() {
  const server = new FakeServer();
  const ana = openView(server);
  const other = openView(server, { who: ben });
  await server.quiet();
  return { server, ana, other };
}

const caretsIn = (view: PageView) => [...view.editor.view.dom.querySelectorAll(".caret")];

describe("the caret of somebody else", () => {
  it("is drawn where they are, in their colour, with their name", async () => {
    const { server, ana, other } = await two();
    caretAt(other, 1, 3);
    await server.quiet();
    const [caret] = caretsIn(ana);
    expect(caret).toHaveClass("caret-3");
    expect(caret?.querySelector(".caret-name")).toHaveAttribute("data-name", "Ben");
    // It adds no letter to the line: what is read, copied or compared is the text alone.
    expect(ana.editor.view.dom.textContent).toBe("firstsecond");
    // Between "sec" and "ond".
    expect(caret?.previousSibling?.textContent).toBe("sec");
    // The name is for the eye. A screen reader hears who is here from the head of the page.
    expect(caret).toHaveAttribute("aria-hidden", "true");
    expect(caretsIn(other)).toEqual([]);
  });

  it("is told to the server as a place and nothing else: who they are, the server says", async () => {
    const { server, other } = await two();
    caretAt(other, 1, 3);
    await server.quiet();
    const said = server.last.presences.at(-1) ?? "";
    expect(said).toMatch(/^\{"cursor":\{"anchor":\{/);
    expect(said).not.toContain("lastSelection");
    expect(said).not.toContain("user");
  });

  it("goes when they leave", async () => {
    const { server, ana, other } = await two();
    caretAt(other, 1, 3);
    await server.quiet();
    expect(caretsIn(ana)).toHaveLength(1);
    other.close();
    await server.quiet();
    expect(caretsIn(ana)).toEqual([]);
  });

  it("is never taken for text: nothing of it is written into the page", async () => {
    const { server, ana, other } = await two();
    caretAt(other, 1, 3);
    await server.quiet();
    ana.type(0, 5, "!");
    await server.quiet();
    expect(server.text()).toEqual(["first!", "second"]);
    expect(ana.lines()).toEqual(["first!", "second"]);
  });
});
