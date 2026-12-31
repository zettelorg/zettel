import type { PageId } from "@/api/types";
import type { TextQuestion, TextState } from "@/features/search";
import type { IndexState } from "@/lib/title-index";

import { answerTo, localAnswer, textRows, withText } from "./answer";
import type { Asked } from "./asked";
import { placeIsFree, verdictOf, type Guesses } from "./guesses";
import type { Hand } from "./hand";
import type { NearPages, NearRows } from "./near";
import { inOrder, type Row } from "./rows";
import type { Lists } from "./view";

/** Everything that the list is made of, for what is typed now. */
export interface ListInput {
  asked: Asked;
  lists: Lists;
  titles: IndexState<PageId>;
  /** What the server is asked, or `null` when it is asked nothing. */
  question: TextQuestion | null;
  /** `undefined` where there is no server to ask. */
  state: TextState | undefined;
  guesses: Guesses;
  hand: Hand;
  near: NearPages;
  /** The person asked for all pages found by title. */
  all: boolean;
  /** The pages that left the workspace's tree while the list was open. */
  gone: ReadonlySet<PageId>;
}

export interface List {
  rows: readonly Row[];
  /** Whether anything was found. */
  found: boolean;
  /** The server has not answered yet. */
  waiting: boolean;
  /** What stands below all of these: pages that mean the same. */
  near: NearRows;
}

/**
 * The one list of the switcher: what this browser finds by title, then what the server finds, then
 * what can be done. `null` while the titles have not answered. `judged.test.ts` compares
 * the pages in it with those that the quality gate of the search judges.
 */
export function listOf(input: ListInput): List | null {
  const { asked, lists, titles, question, state, all, gone } = input;
  const answer = state === undefined ? null : answerTo(question, state);
  const guesses = input.guesses.now(verdictOf(question, state), placeIsFree(state));
  const local = localAnswer({
    typed: asked.typed(),
    lists,
    titles,
    open: asked.open,
    waits: asked.waits(),
    filtered: asked.chips.length > 0,
    asked: question !== null,
    all,
    guesses,
  });
  if (local === null) return null;
  const listed = new Set<string>(local.rows.map(({ key }) => key));
  const text = textRows({ question, state, listed, gone, late: guesses === "shown" });
  const grows = answer !== null && input.hand.mayGrow(answer.question);
  const rows = inOrder([...withText(local.rows, grows ? answer : null), ...text.rows]);
  return {
    rows,
    near: input.near.now({ question, state, rows, gone }),
    found: local.found || text.fresh > 0,
    waiting: text.waiting,
  };
}
