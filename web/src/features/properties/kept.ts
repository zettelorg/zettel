import { parseId } from "@/api/boundary";
import { readDay } from "@/api/days";
import type { RowSpot } from "@/api/rows";
import type {
  BlockColor,
  PropertyKind,
  PropertyOption,
  PropertyValue,
  RelatedPage,
  SaidValue,
} from "@/api/types";
import { draftsOf, dropDraft, keepDraft, keptDraft, partOf } from "@/lib/drafts";

import { type Change, type RowPlan, TITLE } from "./change";

/**
 * A value that is not stored, as it is written down in this browser. Each cell has a draft of its own, and each tab has its
 * own of a cell, so that nothing which one of them writes takes away what another one has. What is read back
 * is held against what a value can be: another version of the app may have written it.
 */
export interface Kept {
  change: Change;
  /** What stands in a field that is still open. */
  typed: string | null;
  /** Values that went out for this cell without an answer: each may be stored. */
  unheard: readonly (PropertyValue | null)[];
  /** What was wrong with it, if it is no value at all. */
  wrong: string | null;
}

export type DraftOfCell = `form-draft:value:${string}`;

const START = "value:";

/** `scope` says which screen the cell is on, `tab` which page of the browser, and `key` which value it is. */
export const draftOf = (scope: string, tab: string, key: string): DraftOfCell =>
  `form-draft:${START}${scope}:${tab}:${key}`;

/** The drafts of a screen that other tabs have written, by their tab. */
export function draftsByTab(scope: string, mine: string): ReadonlyMap<string, DraftOfCell[]> {
  const start = `${START}${scope}:`;
  const tabs = new Map<string, DraftOfCell[]>();
  for (const name of draftsOf("form-draft")) {
    const [tab = ""] = name.startsWith(start) ? name.slice(start.length).split(":") : [];
    if (tab === "" || tab === mine) continue;
    tabs.set(tab, [...(tabs.get(tab) ?? []), `form-draft:${START}${name.slice(START.length)}`]);
  }
  return tabs;
}

export const keep = (draft: DraftOfCell, kept: Kept): void => void keepDraft(draft, kept);
export const forget = (draft: DraftOfCell): void => dropDraft(draft);

type Reader<T> = (raw: unknown) => T | null;

const text = (raw: unknown): string | null => (typeof raw === "string" ? raw : null);
const idIn = (raw: unknown, name: string): string | undefined =>
  text(partOf(raw, name)) ?? undefined;

/** All that can be read, or `null` as soon as something cannot: half a value is another one. */
function each<T>(raw: unknown, read: Reader<T>): T[] | null {
  if (!Array.isArray(raw)) return null;
  const all = raw.flatMap((one: unknown) => read(one) ?? []);
  return all.length === raw.length ? all : null;
}

const colors = {
  grey: "grey",
  blue: "blue",
  green: "green",
  amber: "amber",
  rose: "rose",
  violet: "violet",
} as const satisfies Record<BlockColor, BlockColor>;
const colorOf = (raw: unknown): BlockColor =>
  Object.values(colors).find((color) => color === partOf(raw, "color")) ?? "grey";

const option: Reader<PropertyOption> = (raw) => {
  const id = parseId("OptionId", idIn(raw, "id"));
  const name = text(partOf(raw, "name"));
  return id === null || name === null ? null : { id, name, color: colorOf(raw) };
};
const tag = (raw: unknown) => {
  const id = parseId("TagId", idIn(raw, "id"));
  const name = text(partOf(raw, "name"));
  return id === null || name === null ? null : { id, name, color: colorOf(raw) };
};
const person = (raw: unknown) => {
  const user_id = parseId("UserId", idIn(raw, "user_id"));
  const display_name = text(partOf(raw, "display_name"));
  return user_id === null || display_name === null ? null : { user_id, display_name };
};
const page: Reader<RelatedPage> = (raw) => {
  const id = parseId("PageId", idIn(raw, "id"));
  const title = text(partOf(raw, "title"));
  if (id === null || title === null) return null;
  const state = partOf(raw, "state") === "trashed" ? "trashed" : "live";
  const kind = partOf(raw, "kind") === "database" ? "database" : "page";
  return { id, title, icon: text(partOf(raw, "icon")), kind, state };
};

/** A value with what was read for it, or `null` if that could not be. */
const made = <T>(part: T | null, value: (part: T) => PropertyValue): PropertyValue | null =>
  part === null ? null : value(part);

const values: Record<PropertyKind, Reader<PropertyValue>> = {
  text: (raw) => made(text(partOf(raw, "text")), (words) => ({ kind: "text", text: words })),
  url: (raw) => made(text(partOf(raw, "url")), (url) => ({ kind: "url", url })),
  number: (raw) => {
    const number = partOf(raw, "number");
    return typeof number === "number" ? { kind: "number", number } : null;
  },
  checkbox: (raw) => {
    const ticked = partOf(raw, "ticked");
    return typeof ticked === "boolean" ? { kind: "checkbox", ticked } : null;
  },
  date: (raw) =>
    made(readDay(text(partOf(raw, "day")) ?? ""), (day) => ({
      kind: "date",
      day,
      last_day: readDay(text(partOf(raw, "last_day")) ?? ""),
    })),
  select: (raw) => made(option(partOf(raw, "option")), (one) => ({ kind: "select", option: one })),
  multi_select: (raw) =>
    made(each(partOf(raw, "options"), option), (options) => ({ kind: "multi_select", options })),
  tags: (raw) => made(each(partOf(raw, "tags"), tag), (tags) => ({ kind: "tags", tags })),
  person: (raw) =>
    made(each(partOf(raw, "people"), person), (people) => ({ kind: "person", people })),
  relation: (raw) =>
    made(each(partOf(raw, "pages"), page), (pages) => ({
      kind: "relation",
      pages,
      has_hidden: partOf(raw, "has_hidden") === true,
    })),
};

const kindOf = (raw: unknown): PropertyKind | null =>
  propertyKinds.find((kind) => kind === raw) ?? null;
const propertyKinds = [
  "text",
  "number",
  "checkbox",
  "date",
  "select",
  "multi_select",
  "tags",
  "person",
  "relation",
  "url",
] as const satisfies readonly PropertyKind[];

/** A value or none. `undefined`: it is neither. */
function valueOrNone(raw: unknown): PropertyValue | null | undefined {
  if (raw === null) return null;
  const kind = kindOf(partOf(raw, "kind"));
  return kind === null ? undefined : (values[kind](raw) ?? undefined);
}

function said(raw: unknown): SaidValue | null {
  if (typeof raw === "string" || typeof raw === "boolean" || typeof raw === "number") return raw;
  return each(raw, text);
}

function spotIn(raw: unknown): RowSpot {
  const after = parseId("PageId", idIn(raw, "row"));
  if (after !== null) return { to: "after", row: after };
  return { to: partOf(raw, "to") === "first" ? "first" : "last" };
}

function planIn(raw: unknown): RowPlan | null {
  if (typeof raw !== "object" || raw === null) return null;
  const all = Object.entries(partOf(raw, "values") ?? {}).flatMap(
    ([id, value]: [string, unknown]) => {
      const one = said(value);
      return one === null ? [] : [[id, one] as const];
    },
  );
  return { values: Object.fromEntries(all), spot: spotIn(partOf(raw, "spot")) };
}

function changeIn(raw: unknown): Change | null {
  const at = parseId("PageId", idIn(raw, "page"));
  const named = idIn(raw, "column");
  const column = named === TITLE ? TITLE : parseId("PropertyId", named);
  const kind = kindOf(partOf(raw, "kind"));
  const [base, next] = [valueOrNone(partOf(raw, "base")), valueOrNone(partOf(raw, "next"))];
  if (at === null || column === null || kind === null) return null;
  if (base === undefined || next === undefined) return null;
  const row = planIn(partOf(raw, "row"));
  return { page: at, column, kind, base, next, ...(row !== null && { row }) };
}

/** What is kept under the name, or `null` for nothing that this version of the app can read. */
export function readKept(draft: DraftOfCell): Kept | null {
  const raw = keptDraft(draft);
  const change = changeIn(partOf(raw, "change"));
  if (change === null) return null;
  const unheard = each(partOf(raw, "unheard"), (one) => {
    const value = valueOrNone(one);
    return value === undefined ? null : { value };
  });
  return {
    change,
    typed: text(partOf(raw, "typed")),
    unheard: unheard?.map(({ value }) => value) ?? [],
    wrong: text(partOf(raw, "wrong")),
  };
}
