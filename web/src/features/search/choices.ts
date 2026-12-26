import type { PageId, PageNode, SpaceId, TagId, UserId } from "@/api/types";
import { pathOf, shortPath, type Sources } from "@/features/home";
import { called, spaceLabel } from "@/features/tree";

import { offeredRanges, rangeLabel, readRange } from "./dates";
import { chips, type Named } from "./filters";
import type { Choice, Known } from "./known";
import type { OpenFilter } from "./shorthand";

/** How many choices a list offers at most. Typing narrows them down. */
export const CHOICES_SHOWN = 8;

/** What a workspace holds that a filter can name. */
export interface Nameable {
  sources: Sources | null;
  tags: readonly Named<TagId>[];
  people: readonly Named<UserId>[];
  /** The page that is open, to offer first. */
  onScreen: PageId | null;
}

const lower = (text: string) => text.toLocaleLowerCase();
const has = (name: string, typed: string) => lower(name).includes(lower(typed));
const is = (name: string, typed: string) => lower(name) === lower(typed);
const sentence = (text: string) => text.charAt(0).toLocaleUpperCase() + text.slice(1);

/** Whoever searches, under the name that always means them. */
const me = (from: Sources): Named<UserId> => ({ id: from.me, name: "me" });

function peopleOf({ sources, people }: Nameable): Named<UserId>[] {
  if (sources === null) return [...people];
  return [me(sources), ...people.filter(({ id }) => id !== sources.me)];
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

function days(kind: "edited" | "created", typed: string): Choice[] {
  const offered = offeredRanges
    .filter(({ word }) => word.startsWith(lower(typed)))
    .map(({ word, range }) => ({ word, range }));
  const read = readRange(typed);
  const all = offered.length === 0 && read !== null ? [{ word: typed, range: read }] : offered;
  return all.map(({ word, range }) => ({
    chip: chips[kind](range),
    label: sentence(rangeLabel(range)),
    hint: `${kind}:${word}`,
  }));
}

/** What a filter that is being typed can become, the best fits first. */
function choicesFor(from: Nameable, { kind, typed }: OpenFilter): Choice[] {
  const named = <Id>(all: readonly Named<Id>[], chip: (named: Named<Id>) => Choice["chip"]) =>
    all
      .filter(({ name }) => has(name, typed))
      .slice(0, CHOICES_SHOWN)
      .map((one): Choice => ({ chip: chip(one), label: sentence(one.name), hint: null }));
  switch (kind) {
    case "in":
      return pagesFor(from, typed).map((page) => ({
        chip: chips.below(pageNamed(page)),
        label: page.title === "" ? "Untitled" : page.title,
        hint: from.sources === null ? null : shortPath(pathOf(from.sources, page)),
      }));
    case "space":
      return named(spacesOf(from), chips.space);
    case "tag":
      return named(from.tags, chips.tag);
    case "by":
      return named(peopleOf(from), chips.by);
    case "edited":
    case "created":
      return days(kind, typed);
  }
}

/** The first of `all` that is called exactly `name`, whatever the case. */
const calledSo = <Id>(all: readonly Named<Id>[], name: string): Named<Id> | null =>
  all.find((one) => is(one.name, name)) ?? null;

/** The page with exactly this title: the open one or one above it first, then any. */
function pageCalled(from: Nameable, title: string): Named<PageId> | null {
  const [near] = pagesFor(from, title).filter((page) => is(page.title, title));
  if (near !== undefined) return pageNamed(near);
  for (const page of from.sources?.tree.byId.values() ?? []) {
    if (is(page.title, title)) return pageNamed(page);
  }
  return null;
}

/** What the filters of a search can name, from what the workspace holds. */
export function knownIn(from: Nameable): Known {
  return {
    lookup: {
      page: (title) => (title === "" ? null : pageCalled(from, title)),
      space: (name) => calledSo(spacesOf(from), name),
      tag: (name) => calledSo(from.tags, name),
      person: (name) => calledSo(peopleOf(from), name),
    },
    choices: (open) => choicesFor(from, open),
  };
}
