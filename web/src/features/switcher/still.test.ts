import { expect, it } from "vitest";

import { aNode } from "@/test/pages";
import { aHit } from "@/test/search";

import type { Offer } from "./actions";
import { GUESS_AFTER_MS } from "./guesses";
import { lists, moreFollow, setUp, textSource } from "./model-testing";
import type { Row } from "./rows";

/** No row moves under a hand or a key: tried with what the two sides can say, in every order in which it can come. */

const pages = Array.from({ length: 12 }, (_, at) => aNode(at + 1, { title: `Page ${at + 1}` }));
const offers: Offer[] = [{ id: "new_named", place: "Private", make: () => undefined }];

/** A small generator, so that a failure happens again. */
function dice(seed: number) {
  let state = seed;
  return (sides: number) => {
    state = (state * 48_271) % 2_147_483_647;
    return state % sides;
  };
}

/** A page found by its title is drawn as it was, whatever the server says of it: a line more would move the others. */
const drawn = (row: Row) => (row.kind === "page" ? { ...row, best: null } : row.key);

function play(seed: number) {
  const roll = dice(seed);
  const some = (most: number) => {
    const from = roll(pages.length);
    return Array.from({ length: roll(most + 1) }, (_, at) => pages[(from + at) % pages.length]);
  };
  const texts = textSource();
  const { model, guess, pass } = setUp(lists({ offers }, pages), texts.source);
  const chosen: string[] = [];
  model.onChosen((row) => chosen.push(row.key));

  let before: readonly unknown[] = [];
  const look = (what: string) => {
    const now = model.view().rows.map(drawn);
    expect(now.slice(0, before.length), `${what}, seed ${seed}`).toEqual(before);
    before = now;
  };

  model.type("page");
  const [sure, guessed] = [some(8), some(8)].map((list) => list.flatMap((one) => one ?? []));
  const listed = new Set(sure?.map(({ id }) => id));
  guess(
    "page",
    sure ?? [],
    (guessed ?? []).filter(({ id }) => !listed.has(id)),
  );
  look("the titles have answered");
  if (roll(3) === 0) {
    pass(GUESS_AFTER_MS);
    look("a moment has passed");
  }
  // Also down to the row that asks for the other titles.
  if (roll(3) === 0) for (let step = roll(7); step >= 0; step -= 1) model.move(1);
  const selected = model.view().selected;
  const hits = some(9).flatMap((page) => (page === undefined ? [] : [aHit(page)]));
  if (roll(5) === 0) texts.fail("unreachable");
  else texts.found(hits, hits.length > 0 && roll(2) === 0 ? { next: moreFollow() } : {});
  look("the server has answered");
  // A page that was selected still is.
  if (selected !== null) expect(model.view().selected, `seed ${seed}`).toBe(selected);
  pass(GUESS_AFTER_MS);
  look("the typing has rested");

  // Enter opens the row that is selected, and with none the best one that there is.
  const first = model.view().selected;
  model.enter("here");
  expect(chosen).toEqual(first === null ? [] : [first]);
}

it("only ever puts rows below those that are there", () => {
  for (let seed = 1; seed <= 400; seed += 1) play(seed);
});
