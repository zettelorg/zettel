import type { PageId } from "@/api/types";
import type { TextQuestion, TextState } from "@/features/search";
import type { IndexState } from "@/lib/title-index";

import { newNamed } from "./actions";
import { answerTo, localNote, noGroups, textNote } from "./answer";
import type { Asked } from "./asked";
import type { LastRows } from "./last-rows";
import type { NearRows } from "./near";
import { switcherRows, withoutGone, type Row } from "./rows";
import { heardOf, linesOf } from "./sentences";
import type { Lists, SwitcherView } from "./view";

/** Everything the model holds that a drawing, or a sentence about it, is made of. */
export interface Shown {
  asked: Asked;
  lists: Lists;
  titles: IndexState<PageId>;
  /** `null` where the server is not asked at all. */
  texts: TextState | null;
  question: TextQuestion | null;
  memory: LastRows<Row>;
  near: NearRows;
  gone: ReadonlySet<PageId>;
  selected: Row["key"] | null;
  pending: boolean;
}

/** The offers to make a page of the text: none while a filter is typed or chosen. */
const offersOf = ({ asked, lists }: Shown) =>
  asked.open === null && asked.chips.length === 0 ? lists.offers : [];

/** The rows on screen: without the pages that are gone, and only the offers once nothing was found. */
function rowsOf(shown: Shown): readonly Row[] {
  const { rows, nothing } = shown.memory;
  // Nothing was found, and the typing has rested: what is left to do is to make the page.
  if (nothing) {
    return switcherRows({ ...noGroups, actions: newNamed(shown.asked.typed(), offersOf(shown)) });
  }
  const tree = shown.lists.sources?.tree;
  return tree === undefined ? rows : withoutGone(rows, (id) => tree.byId.has(id), shown.gone);
}

/** What is said about the list, for the eye and the ear alike. */
function saidOf(shown: Shown, rows: readonly Row[]) {
  const { asked, lists, texts, question, memory } = shown;
  const { open, chips } = asked;
  const typed = asked.typed();
  const answer = texts === null ? null : answerTo(question, texts);
  const words = open?.typed ?? typed.words;
  const note = localNote({
    typed,
    lists,
    titles: shown.titles,
    rows,
    nothing: memory.nothing,
    elsewhere: open !== null || chips.length > 0,
    covered: answer !== null,
  });
  const shownTexts = rows.filter((row) => row.kind === "text").length;
  const textNoteNow = texts === null ? null : textNote(question, texts, shownTexts);
  const readAs = answer?.readAs ?? [];
  const offered = rows.filter((row) => row.kind === "choice").length;
  const picking =
    open === null ? null : { kind: open.kind, list: lists.known.state(open.kind), offered };
  const lines = linesOf({
    note,
    textNote: textNoteNow,
    words,
    chips: chips.length,
    picking,
    pending: asked.pending,
    unread: asked.unread,
    readAs,
    near: shown.near,
    query: answer?.query ?? null,
    titlesOnly: question?.filters.some(({ filter }) => filter === "title_only") ?? false,
    building: answer?.index.index === "building",
  });
  return { words, note, textNote: textNoteNow, readAs, lines };
}

/** What the screen draws, but for what is said to a screen reader: the model holds that. */
export function viewOf(shown: Shown): Omit<SwitcherView, "announcement"> {
  const { asked, memory, pending } = shown;
  const rows = [...rowsOf(shown), ...shown.near.rows];
  const dimmed = memory.dimmed && !memory.nothing;
  const kept = rows.some(({ key }) => key === shown.selected) ? shown.selected : null;
  const said = saidOf(shown, rows);
  return {
    ...said,
    text: asked.box,
    chips: asked.chips,
    picking: asked.open?.kind ?? null,
    rows,
    dimmed,
    selected: dimmed || pending ? null : kept,
    pending,
    canDropFilters: said.note === "nothing" && asked.open === null && asked.chips.length > 0,
    caret: asked.caret,
  };
}

/** What a screen reader is told about the list, once everything that is asked has answered. */
export function announcementFor(shown: Shown): string {
  const { asked, memory } = shown;
  const asks = asked.typed().any || asked.chips.length > 0 || asked.open !== null;
  if (!asks) return "";
  const rows = rowsOf(shown);
  // Nothing was found: what is offered in its place is said too, as no row is selected to say it.
  const [offer] = memory.nothing ? newNamed(asked.typed(), offersOf(shown)) : [];
  const found = memory.dimmed || memory.nothing ? [] : rows;
  return heardOf([...found, ...shown.near.rows], saidOf(shown, rows).lines, offer?.label ?? null);
}
