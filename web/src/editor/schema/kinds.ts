import type { Attributes } from "@tiptap/core";

import type { BlockColor, TextKind } from "@/api/types";
import { tagColors } from "@/ui/Tag";

import { choiceAttribute, flagAttribute, numberAttribute, textAttribute } from "./attributes";

/** What a text block can be. Changing the kind is one attribute, so it never touches the text. */
export const TEXT_KINDS = [
  "paragraph",
  "heading",
  "bulleted",
  "numbered",
  "todo",
  "toggle",
  "quote",
  "callout",
  "link_preview",
  "embed",
] as const satisfies readonly TextKind[];

/**
 * The kinds that show the link of their line as something else: what is known of where it leads, or
 * what the other site shows of it. A line of such a kind that is not one link is a paragraph.
 */
export const LINK_SHOWS = ["link_preview", "embed"] as const satisfies readonly TextKind[];

export type LinkShow = (typeof LINK_SHOWS)[number];

export const linkShowOf = (kind: unknown): LinkShow | null =>
  LINK_SHOWS.find((known) => known === kind) ?? null;

export type { TextKind };

export const HEADING_LEVELS = [1, 2, 3] as const;

export type HeadingLevel = (typeof HEADING_LEVELS)[number];

/** An unknown kind, from a newer version, keeps its attribute and is shown as a paragraph. */
export const displayKind = (kind: unknown): TextKind =>
  TEXT_KINDS.find((known) => known === kind) ?? "paragraph";

export const displayLevel = (level: unknown): HeadingLevel =>
  HEADING_LEVELS.find((known) => known === level) ?? 3;

/** The number a list begins with. */
export const START = { min: 0, max: 999_999_999 };

/** Those that a kind does not use keep their value, so that turning a block back restores it. */
export const textBlockAttributes: Attributes = {
  kind: {
    default: "paragraph",
    parseHTML: (element) =>
      element.getAttribute("data-kind") && displayKind(element.dataset["kind"]),
    renderHTML: ({ kind }) => ({ "data-kind": displayKind(kind) }),
  },
  level: {
    ...numberAttribute("level", { min: 1, max: 3 }),
    renderHTML: ({ kind, level }) => {
      if (kind !== "heading") return {};
      const shown = String(displayLevel(level));
      return { "data-level": shown, role: "heading", "aria-level": shown };
    },
  },
  /** `null` goes on counting from the item before. */
  start: numberAttribute("start", START),
  checked: flagAttribute("checked"),
  icon: textAttribute("icon"),
  color: choiceAttribute("color", tagColors satisfies readonly BlockColor[]),
};
