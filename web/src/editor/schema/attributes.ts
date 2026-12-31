import type { Attribute, Attributes } from "@tiptap/core";

import { limits } from "@/api/limits";

import { readId } from "./ids";

/** What the document stores. `null` means that the attribute is absent. */
type Stored = string | number | boolean | null;

/** Turns what a page we do not control wrote into HTML into a value we store. */
type ReadHtml = (raw: string) => Stored;

const htmlName = (name: string) =>
  `data-${name.replace(/[A-Z]/g, (letter) => `-${letter.toLowerCase()}`)}`;

/**
 * An attribute stored on the node and mirrored as `data-*` in HTML. Where the HTML says nothing the
 * result is `null`, which leaves the word to the rule that matched the element.
 */
function mirrored(name: string, read: ReadHtml, fallback: Stored = null): Partial<Attribute> {
  return {
    default: fallback,
    parseHTML: (element) => {
      const raw = element.getAttribute(htmlName(name));
      return raw === null ? null : read(raw);
    },
    renderHTML: (attributes) => {
      const value: unknown = attributes[name];
      if (typeof value === "number") return value === fallback ? {} : { [htmlName(name)]: value };
      return typeof value === "string" || value === true ? { [htmlName(name)]: String(value) } : {};
    },
  };
}

interface Range {
  min: number;
  max: number;
}

/** A whole number in the range, or `null`: pasted HTML may claim anything. */
export function readWhole(raw: string | null, { min, max }: Range): number | null {
  if (raw === null || !/^\d{1,9}$/.test(raw)) return null;
  const value = Number(raw);
  return value >= min && value <= max ? value : null;
}

export const textAttribute = (name: string) => mirrored(name, (raw) => raw);

export const flagAttribute = (name: string) => mirrored(name, (raw) => raw === "true" || null);

export const numberAttribute = (name: string, range: Range) =>
  mirrored(name, (raw) => readWhole(raw, range));

export const choiceAttribute = (name: string, choices: readonly string[]) =>
  mirrored(name, (raw) => (choices.includes(raw) ? raw : null));

/** Never read from HTML: a pasted block is a new block and must get a new id. */
export const idAttribute: Partial<Attribute> = {
  ...mirrored("id", () => null),
  parseHTML: () => null,
};

export const MAX_INDENT = limits.max_indent;

/** The whole number a stored indent stands for, whatever somebody wrote there. */
export const readIndent = (stored: unknown): number =>
  typeof stored === "number" && stored > 0 ? Math.min(Math.floor(stored), MAX_INDENT) : 0;

export const indentStyle = (indent: number) => `--indent: ${indent}`;

/** The node draws its stored indent itself; only a corrected one needs a decoration. */
const indentAttribute: Partial<Attribute> = {
  ...mirrored("indent", (raw) => readWhole(raw, { min: 0, max: MAX_INDENT }), 0),
  renderHTML: (attributes) => {
    const indent = readIndent(attributes["indent"]);
    return indent === 0 ? {} : { "data-indent": indent, style: indentStyle(indent) };
  },
};

/** Every block carries these. */
export const blockAttributes: Attributes = { id: idAttribute, indent: indentAttribute };

/**
 * The id of a mention, which words that were cut bring back. Whoever puts them down says whether the
 * mention may keep it: `asArrived`.
 */
export const mentionIdAttribute = mirrored("id", readId);
