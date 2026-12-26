import type { PageId, PageNode, SpaceId, TagId, UserId } from "@/api/types";
import { pathOf, shortPath, type Sources } from "@/features/home";
import { called, sentenceStart, spaceLabel, UNTITLED, type Tree } from "@/features/tree";

import { offeredRanges, rangeLabel, readRange } from "./dates";
import { chips, matchAmong, type ListState, type Match, type Named } from "./filters";
import type { Choice, Known, OpenFilter, PickerKind } from "./known";

/** How many choices a list offers at most. Typing narrows them down. */
export const CHOICES_SHOWN = 8;

/** A list that is asked of the server: what it holds, or that it is not there. */
export type Asked<Entry> = readonly Entry[] | "loading" | "unavailable";

/** What a workspace holds that a filter can name. */
export interface Nameable {
  sources: Sources | null;
  tags: Asked<Named<TagId>>;
  people: Asked<Named<UserId>>;
  /** The page that is open, to offer first. */
  onScreen: PageId | null;
  /** The time, for the days that words such as "yesterday" mean. */
  now?: () => number;
}

const lower = (text: string) => text.toLocaleLowerCase();
const has = (name: string, typed: string) => lower(name).includes(lower(typed));
const listOf = <Entry>(asked: Asked<Entry>): readonly Entry[] =>
  typeof asked === "string" ? [] : asked;
const stateOf = (asked: Asked<unknown>): ListState => (typeof asked === "string" ? asked : "ready");

/**
 * Who a search can name. Whoever searches is always among them, as "me", also for somebody who
 * may not ask who the others are: for them the list is that one name.
 */
function peopleOf({ sources, people }: Nameable): Named<UserId>[] {
  const others = listOf(people);
  if (sources === null) return [...others];
  return [{ id: sources.me, name: "me" }, ...others.filter(({ id }) => id !== sources.me)];
}

function spacesOf({ sources }: Nameable): Named<SpaceId>[] {
  if (sources === null) return [];
  return sources.spaces.map((space) => ({ id: space.id, name: spaceLabel(space, sources.me) }));
}

const pageNamed = (page: PageNode): Named<PageId> => ({ id: page.id, name: called(page) });

/** The pages to offer for `in:`: those with the typed words in their title, the open one first. */
function pagesFor({ sources, onScreen }: Nameable, typed: string): PageNode[] {
  if (sources === null) return [];
  const { tree } = sources;
  const open = onScreen === null ? undefined : tree.byId.get(onScreen);
  const near = open === undefined ? [] : [open, ...[...tree.ancestors(open.id)].reverse()];
  if (typed === "") return near.slice(0, CHOICES_SHOWN);
  const found: PageNode[] = near.filter(({ title }) => has(title, typed));
  for (const page of tree.byId.values()) {
    if (found.length >= CHOICES_SHOWN) break;
    if (has(page.title, typed) && !found.includes(page)) found.push(page);
  }
  return found;
}

/**
 * What each written title means in a tree, once it was looked for. A workspace can have a hundred
 * thousand titles, and what is written in the box is read again with every key.
 */
const titlesRead = new WeakMap<Tree, Map<string, Match<PageId>>>();

/** The page that a written title means: by its whole title, or by a part that no other has. */
function pageCalled({ sources }: Nameable, typed: string): Match<PageId> {
  if (sources === null) return { found: "loading" };
  const wanted = lower(typed);
  const read = titlesRead.get(sources.tree) ?? new Map<string, Match<PageId>>();
  titlesRead.set(sources.tree, read);
  const known = read.get(wanted);
  if (known !== undefined) return known;
  let whole: PageNode | undefined;
  const parts: PageNode[] = [];
  for (const page of wanted === "" ? [] : sources.tree.byId.values()) {
    const title = lower(page.title);
    if (title === wanted) {
      whole = page;
      break;
    }
    if (parts.length < 2 && title.includes(wanted)) parts.push(page);
  }
  const [first, second] = parts;
  const one = whole ?? (second === undefined ? first : undefined);
  const match: Match<PageId> =
    one !== undefined
      ? { found: "one", named: pageNamed(one), whole: whole !== undefined }
      : { found: first === undefined ? "none" : "several" };
  read.set(wanted, match);
  return match;
}

function days(kind: "edited" | "created", typed: string, now: number): Choice[] {
  const offered = offeredRanges.filter((word) => word.startsWith(lower(typed)));
  const words: readonly string[] = offered.length > 0 ? offered : [typed];
  return words.flatMap((word) => {
    const range = readRange(word, now);
    if (range === null) return [];
    const label = word === "yesterday" ? "Yesterday" : sentenceStart(rangeLabel(range));
    return [{ chip: chips[kind](range), label, hint: `${kind}:${word}` }];
  });
}

/** What a filter that is being typed can become, the best fits first. */
function choicesFor(from: Nameable, { kind, typed }: OpenFilter): Choice[] {
  const named = <Id>(all: readonly Named<Id>[], chip: (named: Named<Id>) => Choice["chip"]) =>
    all
      .filter(({ name }) => has(name, typed))
      .slice(0, CHOICES_SHOWN)
      // A name is written as its owner wrote it: "iOS" is no "IOS". Only "me" is a word of ours.
      .map((one): Choice => ({
        chip: chip(one),
        label: one.name === "me" ? "Me" : one.name,
        hint: null,
      }));
  switch (kind) {
    case "in":
      return pagesFor(from, typed).map((page) => ({
        chip: chips.below(pageNamed(page)),
        label: page.title === "" ? UNTITLED : page.title,
        hint: from.sources === null ? null : shortPath(pathOf(from.sources, page)),
      }));
    case "space":
      return named(spacesOf(from), chips.space);
    case "tag":
      return named(listOf(from.tags), chips.tag);
    case "by":
      return named(peopleOf(from), chips.by);
    case "edited":
    case "created":
      return days(kind, typed, (from.now ?? Date.now)());
  }
}

/** Whether the list that a kind of filter chooses from is there. */
function stateFor(from: Nameable, kind: PickerKind): ListState {
  switch (kind) {
    case "in":
    case "space":
      return from.sources === null ? "loading" : "ready";
    case "tag":
      return stateOf(from.tags);
    case "by":
      // Whoever may not ask who is here has "me", and that is a list.
      return from.people === "loading" ? "loading" : "ready";
    case "edited":
    case "created":
      return "ready";
  }
}

/** The match among a list that may not be there: until it is, nothing can be said. */
function among<Id>(state: ListState, all: readonly Named<Id>[], name: string): Match<Id> {
  return state === "ready" ? matchAmong(all, name) : { found: state };
}

/** What the filters of a search can name, from what the workspace holds. */
export function knownIn(from: Nameable): Known {
  const state = (kind: PickerKind) => stateFor(from, kind);
  return {
    lookup: {
      page: (title) => pageCalled(from, title),
      space: (name) => among(state("space"), spacesOf(from), name),
      tag: (name) => among(state("tag"), listOf(from.tags), name),
      person: (name) => among(state("by"), peopleOf(from), name),
      days: (text) => readRange(text, (from.now ?? Date.now)()),
    },
    choices: (open) => choicesFor(from, open),
    state,
  };
}
