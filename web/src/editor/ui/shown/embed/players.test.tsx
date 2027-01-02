import type { JSONContent } from "@tiptap/core";
import { act, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { WAY_IN } from "@/ui/shown/html";

import { storedPage } from "../../../fuzz/seed";
import { madeId } from "../../../schema/ids";
import { moveDown, moveUp } from "../../../flat/moving";
import {
  caretAt,
  closePagesAfterEach,
  type OpenPage,
  openPairOn,
  openStored,
  run,
} from "../../testing";
import { fakeLinks, FRAME, line, linkLine, VIDEO } from "../link/testing";
import { comes, html, lastFrame } from "../testing";
import { TOOK_KEYBOARD } from "@/ui/shown/embed/Player";
import {
  madeWay,
  NO_PLAYERS,
  onPage,
  type Player,
  type Players,
  playerOf,
  type Pressed,
  put,
} from "@/ui/shown/embed/players";

closePagesAfterEach();
afterEach(() => vi.unstubAllGlobals());

const OTHER = "https://vimeo.com/1084537";
const OTHER_FRAME = "https://player.vimeo.com/video/1084537?dnt=1";

const players = () => [...document.querySelectorAll("iframe.blk-embed-frame")];
const sources = () => players().map((frame) => frame.getAttribute("src"));
const asks = () => screen.queryAllByRole("button", { name: "Show the video" });

/** A page with these blocks between two lines, whose reader may be shown players. */
function open(...blocks: Parameters<typeof storedPage>[0]) {
  vi.stubGlobal("isSecureContext", true);
  const page = storedPage([line("above", "above"), ...blocks, line("below", "below")]);
  return openStored(page, { clientId: 100, ui: [{ links: fakeLinks().links }] });
}

async function ask(at: number) {
  const button = asks().at(at);
  if (button === undefined) throw new Error("There is no such button");
  await userEvent.click(button);
}

describe("what a reader has of the players of a page", () => {
  const at = (block: string, frame = "one"): Pressed => ({ block: madeId(block), frame });
  const KEYS = [at("a"), at("b"), at("c")];
  const STATES: Player[] = ["card", "shown", "closed"];
  type Change = (all: Players) => Players;
  const without =
    (gone: Pressed): Change =>
    (all) =>
      onPage(all, (block) => block !== gone.block);
  /** Every change that there is: one of the players becomes something, its block leaves, or all make way. */
  const CHANGES: Change[] = [
    ...KEYS.flatMap((key) => STATES.map((to) => (all: Players) => put(all, key, to))),
    ...KEYS.map(without),
    madeWay,
  ];
  const after = (...changes: Change[]) => changes.reduce((all, change) => change(all), NO_PLAYERS);
  const each = (all: Players) => KEYS.map((key) => playerOf(all, key));

  it("is one player at most, after every four changes that there are", () => {
    const rows = CHANGES.flatMap((one) =>
      CHANGES.flatMap((two) =>
        CHANGES.flatMap((three) => CHANGES.map((four) => [one, two, three, four])),
      ),
    );
    for (const row of rows) {
      expect(each(after(...row)).filter((player) => player === "shown").length).toBeLessThanOrEqual(
        1,
      );
    }
  });

  it("is the one that was asked for last, and the one before it is a card as if never asked for", () => {
    const all = after(
      (none) => put(none, at("a"), "shown"),
      (one) => put(one, at("b"), "shown"),
    );
    expect(each(all)).toEqual(["card", "shown", "card"]);
  });

  it("says of one that took the keyboard that it was closed, until that one is asked for again", () => {
    const taken = after(
      (none) => put(none, at("a"), "shown"),
      (one) => put(one, at("a"), "closed"),
      (one) => put(one, at("b"), "shown"),
    );
    expect(each(taken)).toEqual(["closed", "shown", "card"]);
    expect(each(put(taken, at("a"), "shown"))).toEqual(["shown", "card", "card"]);
  });

  it("is none once they make way, and the same as before where none was shown", () => {
    const shown = put(NO_PLAYERS, at("a"), "shown");
    expect(each(madeWay(shown))).toEqual(["card", "card", "card"]);
    // Whoever follows them is told of nothing then.
    expect(madeWay(NO_PLAYERS)).toBe(NO_PLAYERS);
  });

  it("is a card for a block that has no id, which cannot be told from another", () => {
    expect(playerOf(put(NO_PLAYERS, at("a"), "shown"), null)).toBe("card");
  });

  it("is for the address that was pressed, shown or closed: the same block with another is a card", () => {
    expect(playerOf(put(NO_PLAYERS, at("a"), "shown"), at("a", "two"))).toBe("card");
    expect(playerOf(put(NO_PLAYERS, at("a"), "closed"), at("a", "two"))).toBe("card");
  });

  it("has nothing of a block that left the page: one that comes back is a card", () => {
    const all = after(
      (none) => put(none, at("a"), "closed"),
      (one) => put(one, at("b"), "shown"),
    );
    expect(each(without(at("b"))(all))).toEqual(["closed", "card", "card"]);
    expect(each(without(at("a"))(all))).toEqual(["card", "shown", "card"]);
    // Whoever follows them is told of nothing while every block is there.
    expect(onPage(all, () => true)).toBe(all);
    expect(without(at("c"))(all)).toBe(all);
  });
});

describe("the players of a page, as they are drawn", () => {
  it("are one at a time: asking for another makes a card of the one that was shown", async () => {
    open(linkLine("e", "embed", VIDEO), linkLine("f", "embed", OTHER));
    await ask(0);
    expect(sources()).toEqual([FRAME]);
    // The one button that is left is the second block's.
    await ask(0);
    expect(sources()).toEqual([OTHER_FRAME]);
    // The first took no keyboard, and says nothing of one.
    expect(asks()).toHaveLength(1);
    expect(screen.queryByText(TOOK_KEYBOARD)).not.toBeInTheDocument();
    await ask(0);
    expect(sources()).toEqual([FRAME]);
  });

  it("make way when the reader lets the keyboard into an HTML block, before its frame has it", async () => {
    open(linkLine("e", "embed", VIDEO), html("<input>"));
    await ask(0);
    expect(sources()).toEqual([FRAME]);
    const own = lastFrame();
    comes(own);
    // What of other sites is on the page each time that this frame is given the keyboard: it is
    // given it once more a moment later where it did not keep it.
    const beside: (string | null)[][] = [];
    vi.spyOn(own, "focus").mockImplementation(() => {
      beside.push(sources());
    });
    await userEvent.click(screen.getByRole("button", { name: WAY_IN }));
    expect(beside.length).toBeGreaterThan(0);
    expect(beside.flat()).toEqual([]);
    expect(sources()).toEqual([]);
    expect(asks()).toHaveLength(1);
    expect(screen.queryByText(TOOK_KEYBOARD)).not.toBeInTheDocument();
  });

  /** Where the block in the middle begins and ends. */
  const middle = ({ editor }: OpenPage): [number, number] => {
    const from = editor.state.doc.child(0).nodeSize;
    return [from, from + editor.state.doc.child(1).nodeSize];
  };

  it("are cards again when their block went away and comes back with an undo", async () => {
    const page = open(linkLine("e", "embed", VIDEO));
    await ask(0);
    expect(sources()).toEqual([FRAME]);
    act(() => {
      page.editor.view.dispatch(page.editor.state.tr.delete(...middle(page)));
    });
    expect(page.editor.state.doc.childCount).toBe(2);
    act(() => {
      page.editor.commands.undo();
    });
    expect(page.editor.state.doc.child(1).attrs["id"]).toBe("e");
    // Nobody who looks at it now has asked for it.
    expect(sources()).toEqual([]);
    expect(asks()).toHaveLength(1);
  });

  it("are cards again when somebody takes their block away and writes it again, as a program does", async () => {
    const page = open(linkLine("e", "embed", VIDEO));
    await ask(0);
    const [from, to] = middle(page);
    act(() => {
      page.editor.view.dispatch(page.editor.state.tr.delete(from, to));
    });
    expect(sources()).toEqual([]);
    act(() => {
      page.editor.commands.insertContentAt(from, linkLine("e", "embed", VIDEO));
    });
    expect(page.editor.state.doc.child(1).attrs["id"]).toBe("e");
    expect(sources()).toEqual([]);
    expect(asks()).toHaveLength(1);
  });

  it("stay shown when their block is moved: it never left the page", async () => {
    const page = open(linkLine("e", "embed", VIDEO));
    await ask(0);
    const [from, to] = middle(page);
    act(() => {
      const { tr, doc } = page.editor.state;
      page.editor.view.dispatch(tr.delete(from, to).insert(0, doc.child(1)));
    });
    expect(page.editor.state.doc.child(0).attrs["id"]).toBe("e");
    expect(sources()).toEqual([FRAME]);
  });

  /** The one player, and whether it has played on since: a frame that leaves the document, if only for a moment, starts over. */
  function playing(): () => boolean {
    const [frame] = players();
    if (!frame) throw new Error("No player is shown");
    const watcher = new MutationObserver(() => undefined);
    watcher.observe(document.body, { childList: true, subtree: true });
    return () => {
      const left = watcher.takeRecords().flatMap(({ removedNodes }) => [...removedNodes]);
      return players()[0] === frame && !left.some((gone) => gone.contains(frame));
    };
  }

  it.each([
    ["up", [3, 4], moveUp, ["a", "c", "d", "b", VIDEO]],
    ["down", [1, 0], moveDown, [VIDEO, "c", "a", "b", "d"]],
  ])("play on while other blocks are moved across them: %s", async (_way, rows, move, order) => {
    const LINES = ["a", "b"].map((id) => line(id, id));
    const page = openStored(
      storedPage([...LINES, linkLine("e", "embed", VIDEO), line("c", "c"), line("d", "d")]),
      { clientId: 100, ui: [{ links: fakeLinks().links }] },
    );
    await ask(0);
    const playsOn = playing();
    for (const row of rows) {
      caretAt(page, [row, 0]);
      run(page, move);
      run(page, move);
      // And back, and once more: what was moved before is moved again.
      run(page, move === moveUp ? moveDown : moveUp);
      run(page, move);
    }
    expect(playsOn()).toBe(true);
    expect(page.editor.state.doc.children.map(({ textContent }) => textContent)).toEqual(order);
    const texts = [...page.editor.view.dom.querySelectorAll(".blk-text")].map(
      (one) => one.textContent,
    );
    expect(texts).toEqual(page.editor.state.doc.children.map(({ textContent }) => textContent));
  });

  it("play on when their own block is moved, and when somebody else moves one across them", async () => {
    vi.stubGlobal("isSecureContext", true);
    const stored = storedPage([
      line("a", "a"),
      linkLine("e", "embed", VIDEO),
      line("b", "b"),
      line("c", "c"),
    ]);
    const { a: ana, b: ben, sync } = openPairOn(stored, [{ links: fakeLinks().links }]);
    await ask(0);
    const playsOn = playing();
    caretAt(ana, [1, 0]);
    run(ana, moveDown);
    sync();
    expect(playsOn()).toBe(true);
    caretAt(ben, [3, 0], [3, 0], { focus: false });
    run(ben, moveUp);
    run(ben, moveUp);
    run(ben, moveUp);
    sync();
    expect(ana.editor.state.doc.children.map(({ attrs }): unknown => attrs["id"])).toEqual(
      ben.editor.state.doc.children.map(({ attrs }): unknown => attrs["id"]),
    );
    expect(playsOn()).toBe(true);
  });

  it("are none for blocks without an id: a press for one of two would be a press for both", async () => {
    const nameless: JSONContent = { ...linkLine("", "embed", VIDEO), attrs: { kind: "embed" } };
    const page = open(nameless, nameless);
    expect(page.editor.state.doc.child(1).attrs["id"]).toBeNull();
    expect(page.editor.state.doc.child(2).attrs["id"]).toBeNull();
    await ask(0);
    expect(sources()).toEqual([]);
    await ask(1);
    expect(sources()).toEqual([]);
    expect(asks()).toHaveLength(2);
  });
});
