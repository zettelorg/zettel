import { dayOf, readDay } from "@/api/days";
import { limits } from "@/api/limits";
import { fitted, onOneLine, PAGE_TITLE_MAX } from "@/api/single-line";
import type { Day, Person, Property, PropertyOption, PropertyValue, Tag } from "@/api/types";

import { numbers } from "./numbers";

/** What somebody has typed or pasted, as a value of a property. */
export type Read =
  | { is: "value"; value: PropertyValue | null }
  /** Names of options that are not there yet. They are made first, and then the text is read again. */
  | { is: "new_options"; names: string[] }
  | { is: "wrong"; why: string };

/** What a name in a text can mean. */
export interface Known {
  people: readonly Person[];
  tags: readonly Tag[];
}

/** What has to be known of a property to read a value of it. */
type Of = Pick<Property, "kind" | "options">;

const wrong = (why: string): Read => ({ is: "wrong", why });
const none: Read = { is: "value", value: null };
const plain = (name: string) => name.normalize("NFC").trim().toLowerCase();

/** Whether the day comes before the month where the person is, as in 24/12/2026. */
const dayFirst = (() => {
  const parts = new Intl.DateTimeFormat().formatToParts(new Date(2026, 11, 24));
  return (
    parts.findIndex(({ type }) => type === "day") < parts.findIndex(({ type }) => type === "month")
  );
})();

/** What can stand behind a day and is not a part of it: nothing, or a time with its zone. */
const aTime =
  /^(?:[T ]\d{1,2}:\d{2}(?::\d{2}(?:[.,]\d+)?)?(?:\s?[AP]M)?\s?(?:Z|UTC|[+-]\d{2}:?\d{2})?)?$/i;

/** One day, as a spreadsheet or a person writes it. */
export function readOneDay(text: string): Day | null {
  const iso = readDay(text.trim().slice(0, 10));
  if (iso !== null && aTime.test(text.trim().slice(10))) return iso;
  const [, one = "", other = "", year = ""] =
    /^(\d{1,2})[./-](\d{1,2})[./-](\d{4})$/.exec(text.trim()) ?? [];
  if (year === "") return null;
  const [date, month] = dayFirst || text.includes(".") ? [one, other] : [other, one];
  return dayOf(Number(year), Number(month), Number(date));
}

function readDays(text: string): Read {
  const one = readOneDay(text);
  if (one !== null) return { is: "value", value: { kind: "date", day: one, last_day: null } };
  const halves = text.split(/\s*(?:–|—|\s-\s|\/(?=\d{4}-)|\bto\b)\s*/u);
  const [first, last] = halves.map(readOneDay);
  if (halves.length !== 2 || first == null || last == null) return wrong(`“${text}” is no date.`);
  const [from, to] = first <= last ? [first, last] : [last, first];
  return { is: "value", value: { kind: "date", day: from, last_day: from === to ? null : to } };
}

const yes = new Set(["true", "yes", "1", "x", "✓", "☑", "checked", "on"]);
const no = new Set(["false", "no", "0", "", "☐", "unchecked", "off"]);

function readTicked(text: string): Read {
  const said = plain(text);
  if (yes.has(said)) return { is: "value", value: { kind: "checkbox", ticked: true } };
  if (no.has(said)) return { is: "value", value: { kind: "checkbox", ticked: false } };
  return wrong(`“${text}” is neither yes nor no.`);
}

function readUrl(text: string): Read {
  const typed = text.trim();
  // An address is mostly typed without its beginning. Digits behind a colon are the port of a server.
  const url = /^(?:mailto|tel):|^[a-z][a-z0-9+.-]*:(?!\d)/i.test(typed)
    ? typed
    : `https://${typed}`;
  const isAddress = URL.canParse(url) && /^(?:https?|mailto|tel):/i.test(url) && !/\s/.test(typed);
  if (!isAddress) return wrong(`“${text}” is no address.`);
  return url.length > limits.link_chars
    ? wrong("This address is too long.")
    : { is: "value", value: { kind: "url", url } };
}

/** A name in quotes as it was before them, and any other as it is. */
const unquoted = (name: string): string =>
  /^"(?:[^"]|"")*"$/.test(name) ? name.slice(1, -1).replaceAll('""', '"') : name;

/** The names in a cell that holds several. A name with a comma stands in quotes, or alone: so the whole text is tried first. */
export function namesOf(text: string, isName: (name: string) => boolean): string[] {
  if (isName(text)) return [text.trim()];
  const parts = text.match(/(?:\s*"(?:[^"]|"")*"\s*(?=[,;\n]|$))|[^,;\n]+/g) ?? [];
  return parts.map((name) => unquoted(name.trim()).trim()).filter((name) => name !== "");
}

function readOptions(text: string, { kind, options = [] }: Of): Read {
  const named = (name: string): PropertyOption | undefined =>
    options.find((option) => plain(option.name) === plain(name));
  const isOne = kind === "select";
  const names = isOne
    ? [unquoted(text.trim())]
    : namesOf(text, (name) => named(name) !== undefined);
  const missing = names.filter((name) => named(name) === undefined);
  if (missing.length > 0) return { is: "new_options", names: [...new Set(missing)] };
  const found = [...new Set(names.flatMap((name) => named(name) ?? []))];
  const [first] = found;
  if (first === undefined) return none;
  return {
    is: "value",
    value: isOne ? { kind: "select", option: first } : { kind: "multi_select", options: found },
  };
}

function readNames<Thing>(
  text: string,
  things: readonly Thing[],
  nameOf: (thing: Thing) => string,
  what: string,
): { found: Thing[] } | { missing: string } {
  const named = (name: string) => things.find((thing) => plain(nameOf(thing)) === plain(name));
  const names = namesOf(text, (name) => named(name) !== undefined);
  const missing = names.find((name) => named(name) === undefined);
  return missing === undefined
    ? { found: [...new Set(names.flatMap((name) => named(name) ?? []))] }
    : { missing: `${what} is called “${missing}”.` };
}

const count = new Intl.NumberFormat();

/** A text as long as it is, or what is too much of it: nothing is cut off without a word. */
function readText(text: string, max: number): Read {
  const { cut } = fitted(text, max);
  return cut === 0
    ? { is: "value", value: text === "" ? null : { kind: "text", text } }
    : wrong(
        `There is room for ${count.format(max)} characters, and this has ${count.format(max + cut)}.`,
      );
}

/** The name of a row, which is the title of its page: any text, on one line. */
export const readTitle = (text: string): Read => readText(onOneLine(text).trim(), PAGE_TITLE_MAX);

const readers: Record<Property["kind"], (text: string, property: Of, known: Known) => Read> = {
  text: (text) => readText(text.trim(), limits.cell_chars),
  number: (text) => {
    const number = numbers.read(text);
    return number === null
      ? wrong(`“${text}” is no number.`)
      : { is: "value", value: { kind: "number", number } };
  },
  checkbox: readTicked,
  date: readDays,
  select: readOptions,
  multi_select: readOptions,
  url: readUrl,
  person: (text, _property, { people }) => {
    const read = readNames(text, people, ({ display_name }) => display_name, "Nobody here");
    return "missing" in read
      ? wrong(read.missing)
      : { is: "value", value: { kind: "person", people: read.found } };
  },
  tags: (text, _property, { tags }) => {
    const read = readNames(text, tags, ({ name }) => name, "No tag");
    return "missing" in read
      ? wrong(read.missing)
      : { is: "value", value: { kind: "tags", tags: read.found } };
  },
  // A title is no name: several pages can have the same one.
  relation: () => wrong("Pages are chosen in the cell itself."),
};

/** Reads a text as a value of a property. White space alone is no value, whatever the kind. */
export function readValue(text: string, property: Of, known: Known): Read {
  return text.trim() === "" && property.kind !== "checkbox"
    ? none
    : readers[property.kind](text, property, known);
}
