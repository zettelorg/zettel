import type { BlockColor } from "@/api/types";

import type { Target } from "../../flat/turnInto";
import { colourName, COLOURS as PALETTE } from "../format/colours";

/** What choosing a block from a menu does. */
export type Make =
  /** A line of text of that kind, or code. */
  | { is: "text"; target: Target; color: BlockColor | null }
  | { is: "divider" }
  | { is: "contents" }
  | { is: "table" }
  | { is: "image" }
  | { is: "file" }
  | { is: "pageLink" }
  | { is: "subpage" }
  | { is: "database" }
  | { is: "databaseView" }
  /** Help of a language model: it goes on writing, or writes what the person says. */
  | { is: "goOn" }
  | { is: "write" };

/** A sign and a few words under the name of a block: all colours of a callout share one. */
export type BlockLook =
  | "text"
  | "h1"
  | "h2"
  | "h3"
  | "bulleted"
  | "numbered"
  | "todo"
  | "toggle"
  | "quote"
  | "callout"
  | "code"
  | "divider"
  | "contents"
  | "image"
  | "file"
  | "html"
  | "mermaid"
  | "math"
  | "linkPreview"
  | "embed"
  | "table"
  | "pageLink"
  | "subpage"
  | "database"
  | "databaseView"
  | "goOn"
  | "write"
  | "colouredCallout";

export interface BlockChoice {
  id: string;
  label: string;
  group: "Basic blocks" | "Media and links" | "Help with writing" | "Callout colours";
  /** What it is drawn with, once that has been fetched (`looks.ts`). */
  look: BlockLook;
  /** The Markdown that makes the same block while typing. */
  shortcut: string | null;
  /** Other words people look for it with. */
  words: readonly string[];
  make: Make;
}

type Row = [look: BlockLook, label: string, shortcut: string | null, words: string, make: Make];

const text = (target: Target): Make => ({ is: "text", target, color: null });

const BASIC: Row[] = [
  ["text", "Text", null, "paragraph plain p", text({ kind: "paragraph" })],
  ["h1", "Heading 1", "#", "h1 title big", text({ kind: "heading", level: 1 })],
  ["h2", "Heading 2", "##", "h2 subtitle", text({ kind: "heading", level: 2 })],
  ["h3", "Heading 3", "###", "h3", text({ kind: "heading", level: 3 })],
  ["bulleted", "Bulleted list", "-", "ul bullet unordered point", text({ kind: "bulleted" })],
  ["numbered", "Numbered list", "1.", "ol ordered number steps", text({ kind: "numbered" })],
  ["todo", "To-do list", "[]", "task checkbox check todo", text({ kind: "todo" })],
  ["toggle", "Toggle", ">", "collapse fold details", text({ kind: "toggle" })],
  ["quote", "Quote", '"', "blockquote citation", text({ kind: "quote" })],
  ["callout", "Callout", null, "note info warning tip box", text({ kind: "callout" })],
  ["code", "Code block", "```", "snippet pre source", text({ kind: "code" })],
  ["divider", "Divider", "---", "hr rule line separator", { is: "divider" }],
  ["contents", "Contents", null, "toc outline index", { is: "contents" }],
];

const MEDIA: Row[] = [
  ["image", "Image", null, "picture photo img", { is: "image" }],
  ["file", "File", null, "attachment upload pdf", { is: "file" }],
  ["html", "HTML", null, "web script css javascript embed", text({ kind: "html" })],
  ["mermaid", "Diagram", null, "mermaid flowchart chart graph sequence", text({ kind: "mermaid" })],
  ["math", "Formula", "$$", "math latex tex equation", text({ kind: "math" })],
  [
    "linkPreview",
    "Link preview",
    null,
    "bookmark card url website",
    text({ kind: "link_preview" }),
  ],
  [
    "embed",
    "Embed",
    null,
    "youtube vimeo loom spotify openstreetmap video iframe",
    text({ kind: "embed" }),
  ],
  ["table", "Table", null, "grid cells", { is: "table" }],
  ["pageLink", "Link to page", "[[", "mention reference", { is: "pageLink" }],
  ["subpage", "Sub-page", null, "child new page", { is: "subpage" }],
  ["database", "New database", null, "rows table board calendar", { is: "database" }],
  [
    "databaseView",
    "Existing database",
    null,
    "rows table board calendar view linked",
    { is: "databaseView" },
  ],
];

const HELP: Row[] = [
  ["goOn", "Continue writing", null, "ai assistant generate", { is: "goOn" }],
  ["write", "Ask for text", null, "ai assistant write generate draft", { is: "write" }],
];

const COLOURS: Row[] = PALETTE.map((color): Row => [
  "colouredCallout",
  `${colourName(color)} callout`,
  null,
  "colour color background",
  { is: "text", target: { kind: "callout" }, color },
]);

const choices = (group: BlockChoice["group"], rows: readonly Row[]): BlockChoice[] =>
  rows.map(([look, label, shortcut, words, make]) => ({
    id: make.is === "text" && make.color !== null ? `callout-${make.color}` : look,
    label,
    group,
    look,
    shortcut,
    words: words.split(" "),
    make,
  }));

/** Every block a person can ask for, in the order of the menu. */
export const BLOCK_CHOICES: readonly BlockChoice[] = [
  ...choices("Basic blocks", BASIC),
  ...choices("Media and links", MEDIA),
  ...choices("Help with writing", HELP),
  ...choices("Callout colours", COLOURS),
];

/** The kinds a block of text can be turned into. */
export const TEXT_CHOICES: readonly BlockChoice[] = BLOCK_CHOICES.filter(
  ({ make, group }) => make.is === "text" && group === "Basic blocks",
);
