import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { storedPage } from "../../../fuzz/seed";
import { closePagesAfterEach, openStored } from "../../testing";
import { WAY_IN } from "../html/HtmlBlock";
import { fakeLinks, FRAME, line, linkLine, VIDEO } from "../link/testing";
import { comes, html, lastFrame } from "../testing";
import { TOOK_KEYBOARD } from "./EmbedBlock";
import { madeWay, NO_PLAYERS, type Player, type Players, playerOf, put } from "./pressed";

closePagesAfterEach();
afterEach(() => vi.unstubAllGlobals());

const OTHER = "https://vimeo.com/1084537";
const OTHER_FRAME = "https://player.vimeo.com/video/1084537?dnt=1";

const players = () => [...document.querySelectorAll("iframe.blk-embed-frame")];
const sources = () => players().map((frame) => frame.getAttribute("src"));
const asks = () => screen.getAllByRole("button", { name: "Show the video" });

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
  const KEYS = ["a", "b", "c"];
  const STATES: Player[] = ["card", "shown", "closed"];
  type Change = (all: Players) => Players;
  /** Every change that there is: one of the players becomes something, or all make way. */
  const CHANGES: Change[] = [
    ...KEYS.flatMap((key) => STATES.map((to) => (all: Players) => put(all, key, to))),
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
      (none) => put(none, "a", "shown"),
      (one) => put(one, "b", "shown"),
    );
    expect(each(all)).toEqual(["card", "shown", "card"]);
  });

  it("says of one that took the keyboard that it was closed, until that one is asked for again", () => {
    const taken = after(
      (none) => put(none, "a", "shown"),
      (one) => put(one, "a", "closed"),
      (one) => put(one, "b", "shown"),
    );
    expect(each(taken)).toEqual(["closed", "shown", "card"]);
    expect(each(put(taken, "a", "shown"))).toEqual(["shown", "card", "card"]);
  });

  it("is none once they make way, and the same as before where none was shown", () => {
    const shown = put(NO_PLAYERS, "a", "shown");
    expect(each(madeWay(shown))).toEqual(["card", "card", "card"]);
    // Whoever follows them is told of nothing then.
    expect(madeWay(NO_PLAYERS)).toBe(NO_PLAYERS);
  });

  it("is a card for a block that has no id, which cannot be told from another", () => {
    expect(playerOf(put(NO_PLAYERS, "a", "shown"), null)).toBe("card");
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
    const gets = vi.spyOn(own, "focus").mockImplementation(() => {
      // No frame of another site is on the page when this one gets the keyboard.
      expect(sources()).toEqual([]);
    });
    await userEvent.click(screen.getByRole("button", { name: WAY_IN }));
    expect(gets).toHaveBeenCalled();
    expect(sources()).toEqual([]);
    expect(asks()).toHaveLength(1);
    expect(screen.queryByText(TOOK_KEYBOARD)).not.toBeInTheDocument();
  });
});
