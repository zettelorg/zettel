import type { PageId } from "@/api/types";
import type { Chip, OpenFilter, TextQuestion, TextState } from "@/features/search";
import type { IndexState } from "@/lib/title-index";

import { newNamed, type Typed } from "./actions";
import { answerTo, localNote, noGroups, textNote } from "./answer";
import type { LastRows } from "./last-rows";
import { described, switcherRows, withoutGone, type Row } from "./rows";
import type { Lists, SwitcherView } from "./view";

/** Everything the model holds that a drawing, or a sentence about it, is made of. */
export interface Shown {
  text: string;
  typed: Typed;
  /** The filter that is being typed. */
  open: OpenFilter | null;
  chips: readonly Chip[];
  lists: Lists;
  titles: IndexState<PageId>;
  /** `null` where the server is not asked at all. */
  texts: TextState | null;
  question: TextQuestion | null;
  memory: LastRows<Row>;
  gone: ReadonlySet<PageId>;
  selected: Row["key"] | null;
  pending: boolean;
}

/** The offers to make a page of the text: none while a filter is typed or chosen. */
const offersOf = ({ open, chips, lists }: Shown) =>
  open === null && chips.length === 0 ? lists.offers : [];

/** The rows on screen: without the pages that are gone, and only the offers once nothing was found. */
function rowsOf(shown: Shown): readonly Row[] {
  const { rows, nothing } = shown.memory;
  // Nothing was found, and the typing has rested: what is left to do is to make the page.
  if (nothing)
    return switcherRows({ ...noGroups, actions: newNamed(shown.typed, offersOf(shown)) });
  const tree = shown.lists.sources?.tree;
  return tree === undefined ? rows : withoutGone(rows, (id) => tree.byId.has(id), shown.gone);
}

/** What the screen draws, but for what is said to a screen reader: the model holds that. */
export function viewOf(shown: Shown): Omit<SwitcherView, "announcement"> {
  const { typed, open, chips, texts, question, memory, pending } = shown;
  const rows = rowsOf(shown);
  const dimmed = memory.dimmed && !memory.nothing;
  const kept = rows.some(({ key }) => key === shown.selected) ? shown.selected : null;
  return {
    text: shown.text,
    words: open?.typed ?? typed.words,
    chips,
    picking: open?.kind ?? null,
    rows,
    dimmed,
    selected: dimmed || pending ? null : kept,
    pending,
    note: localNote({
      typed,
      lists: shown.lists,
      titles: shown.titles,
      rows,
      nothing: memory.nothing,
      elsewhere: open !== null || chips.length > 0,
    }),
    textNote:
      texts === null
        ? null
        : textNote(question, texts, rows.filter((row) => row.kind === "text").length),
    readAs: texts === null ? [] : (answerTo(question, texts)?.readAs ?? []),
  };
}

/** Nothing was found. What is offered in its place is said too: no row is selected to say it. */
function nothingFound(shown: Shown): string {
  if (shown.chips.length > 0) return "Nothing found with these filters";
  const [offer] = newNamed(shown.typed, offersOf(shown));
  return offer === undefined ? "Nothing found" : `Nothing found. Arrow down for: ${offer.label}`;
}

/** What a screen reader is told about the list, once everything that is asked has answered. */
export function announcementFor(shown: Shown): string {
  const { rows, dimmed, nothing } = shown.memory;
  const asks = shown.typed.any || shown.chips.length > 0 || shown.open !== null;
  if (!asks) return "";
  return dimmed || nothing || described(rows) === "" ? nothingFound(shown) : described(rows);
}
