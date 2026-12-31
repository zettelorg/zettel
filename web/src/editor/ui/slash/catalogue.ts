import {
  AppWindow,
  Code,
  FilePlus,
  FileText,
  Heading1,
  Heading2,
  Heading3,
  Image,
  Info,
  List,
  ListOrdered,
  type LucideIcon,
  Minus,
  PanelTop,
  Paperclip,
  Play,
  SquareCheck,
  SquareChevronRight,
  Table,
  TextQuote,
  Type,
  Workflow,
} from "lucide-react";

import type { BlockColor } from "@/api/types";

import type { Target } from "../../flat/turnInto";
import { colourName, COLOURS as PALETTE } from "../format/colours";

/** What choosing a block from a menu does. */
export type Make =
  /** A line of text of that kind, or code. */
  | { is: "text"; target: Target; color: BlockColor | null }
  | { is: "divider" }
  | { is: "table" }
  | { is: "image" }
  | { is: "file" }
  | { is: "pageLink" }
  | { is: "subpage" }
  | { is: "database" };

export interface BlockChoice {
  id: string;
  label: string;
  hint: string;
  group: "Basic blocks" | "Media and links" | "Callout colours";
  icon: LucideIcon;
  /** The Markdown that makes the same block while typing. */
  shortcut: string | null;
  /** Other words people look for it with. */
  words: readonly string[];
  make: Make;
}

type Row = [
  id: string,
  label: string,
  hint: string,
  icon: LucideIcon,
  shortcut: string | null,
  words: string,
  make: Make,
];

const text = (target: Target): Make => ({ is: "text", target, color: null });

const BASIC: Row[] = [
  ["text", "Text", "Plain paragraph", Type, null, "paragraph plain p", text({ kind: "paragraph" })],
  [
    "h1",
    "Heading 1",
    "Page section",
    Heading1,
    "#",
    "h1 title big",
    text({ kind: "heading", level: 1 }),
  ],
  [
    "h2",
    "Heading 2",
    "Section heading",
    Heading2,
    "##",
    "h2 subtitle",
    text({ kind: "heading", level: 2 }),
  ],
  ["h3", "Heading 3", "Small heading", Heading3, "###", "h3", text({ kind: "heading", level: 3 })],
  [
    "bulleted",
    "Bulleted list",
    "A simple list",
    List,
    "-",
    "ul bullet unordered point",
    text({ kind: "bulleted" }),
  ],
  [
    "numbered",
    "Numbered list",
    "A list in order",
    ListOrdered,
    "1.",
    "ol ordered number steps",
    text({ kind: "numbered" }),
  ],
  [
    "todo",
    "To-do list",
    "Track tasks with checkboxes",
    SquareCheck,
    "[]",
    "task checkbox check todo",
    text({ kind: "todo" }),
  ],
  [
    "toggle",
    "Toggle",
    "Hide and show content",
    SquareChevronRight,
    ">",
    "collapse fold details",
    text({ kind: "toggle" }),
  ],
  [
    "quote",
    "Quote",
    "Somebody else's words",
    TextQuote,
    '"',
    "blockquote citation",
    text({ kind: "quote" }),
  ],
  [
    "callout",
    "Callout",
    "Make a note stand out",
    Info,
    null,
    "note info warning tip box",
    text({ kind: "callout" }),
  ],
  [
    "code",
    "Code block",
    "Code with highlighting",
    Code,
    "```",
    "snippet pre source",
    text({ kind: "code" }),
  ],
  [
    "divider",
    "Divider",
    "A line between sections",
    Minus,
    "---",
    "hr rule line separator",
    { is: "divider" },
  ],
];

const MEDIA: Row[] = [
  ["image", "Image", "Upload or paste", Image, null, "picture photo img", { is: "image" }],
  ["file", "File", "Attach any file", Paperclip, null, "attachment upload pdf", { is: "file" }],
  [
    "html",
    "HTML",
    "Shows what your HTML makes",
    AppWindow,
    null,
    "web script css javascript embed",
    text({ kind: "html" }),
  ],
  [
    "mermaid",
    "Diagram",
    "Drawn from text, with Mermaid",
    Workflow,
    null,
    "mermaid flowchart chart graph sequence",
    text({ kind: "mermaid" }),
  ],
  [
    "linkPreview",
    "Link preview",
    "Shows where a link leads",
    PanelTop,
    null,
    "bookmark card url website",
    text({ kind: "link_preview" }),
  ],
  [
    "embed",
    "Embed",
    "A video, a map or a player",
    Play,
    null,
    "youtube vimeo loom spotify openstreetmap video iframe",
    text({ kind: "embed" }),
  ],
  ["table", "Table", "Rows and columns", Table, null, "grid cells", { is: "table" }],
  [
    "pageLink",
    "Link to page",
    "Reference another page",
    FileText,
    "[[",
    "mention reference",
    { is: "pageLink" },
  ],
  [
    "subpage",
    "Sub-page",
    "A new page inside this one",
    FilePlus,
    null,
    "child new page",
    { is: "subpage" },
  ],
  ["database", "Database", "Table, board or calendar", Table, null, "rows", { is: "database" }],
];

const COLOURS: Row[] = PALETTE.map((color) => [
  `callout-${color}`,
  `${colourName(color)} callout`,
  "A callout in this colour",
  Info,
  null,
  "colour color background",
  { is: "text", target: { kind: "callout" }, color },
]);

const choices = (group: BlockChoice["group"], rows: readonly Row[]): BlockChoice[] =>
  rows.map(([id, label, hint, icon, shortcut, words, make]) => ({
    id,
    label,
    hint,
    group,
    icon,
    shortcut,
    words: words.split(" "),
    make,
  }));

/** Every block a person can ask for, in the order of the menu. */
export const BLOCK_CHOICES: readonly BlockChoice[] = [
  ...choices("Basic blocks", BASIC),
  ...choices("Media and links", MEDIA),
  ...choices("Callout colours", COLOURS),
];

/** The kinds a block of text can be turned into. */
export const TEXT_CHOICES: readonly BlockChoice[] = BLOCK_CHOICES.filter(
  ({ make, group }) => make.is === "text" && group === "Basic blocks",
);
