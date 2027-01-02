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
  Minus,
  PanelTop,
  Paperclip,
  PenLine,
  Play,
  Sigma,
  Sparkles,
  SquareCheck,
  SquareChevronRight,
  Table,
  Table2,
  TableOfContents,
  TextQuote,
  Type,
  Workflow,
  type LucideIcon,
} from "lucide-react";

import type { Look } from "../suggest/suggest";
import type { BlockLook } from "./catalogue";

/** What an entry of a menu is drawn with: a sign, or for a page its own emoji, and a few words. */
export interface Drawn {
  icon: LucideIcon | string;
  hint: string;
}

/**
 * The signs of the blocks and the words under their names. They are drawn alone and answer no key, so they come with
 * what draws the menus (`format/formatParts.ts`).
 */
export const BLOCK_LOOKS: Record<BlockLook, { icon: LucideIcon; hint: string }> = {
  text: { icon: Type, hint: "Plain paragraph" },
  h1: { icon: Heading1, hint: "Page section" },
  h2: { icon: Heading2, hint: "Section heading" },
  h3: { icon: Heading3, hint: "Small heading" },
  bulleted: { icon: List, hint: "A simple list" },
  numbered: { icon: ListOrdered, hint: "A list in order" },
  todo: { icon: SquareCheck, hint: "Track tasks with checkboxes" },
  toggle: { icon: SquareChevronRight, hint: "Hide and show content" },
  quote: { icon: TextQuote, hint: "Somebody else's words" },
  callout: { icon: Info, hint: "Make a note stand out" },
  code: { icon: Code, hint: "Code with highlighting" },
  divider: { icon: Minus, hint: "A line between sections" },
  contents: { icon: TableOfContents, hint: "The headings of this page" },
  image: { icon: Image, hint: "Upload or paste" },
  file: { icon: Paperclip, hint: "Attach any file" },
  html: { icon: AppWindow, hint: "Shows what your HTML makes" },
  math: { icon: Sigma, hint: "In the notation of LaTeX" },
  mermaid: { icon: Workflow, hint: "Drawn from text, with Mermaid" },
  linkPreview: { icon: PanelTop, hint: "Shows where a link leads" },
  embed: { icon: Play, hint: "A video, a map or a player" },
  table: { icon: Table, hint: "Rows and columns" },
  pageLink: { icon: FileText, hint: "Reference another page" },
  goOn: { icon: PenLine, hint: "From what stands above" },
  write: { icon: Sparkles, hint: "Say what it should be" },
  subpage: { icon: FilePlus, hint: "A new page inside this one" },
  database: { icon: Table2, hint: "Inside this page, shown here" },
  databaseView: { icon: Table2, hint: "Show one that is there" },
  colouredCallout: { icon: Info, hint: "A callout in this colour" },
};

export function drawnWith(look: Look): Drawn {
  switch (look.is) {
    case "block":
      return BLOCK_LOOKS[look.block];
    case "page":
      return { icon: look.icon ?? (look.isDatabase ? Table2 : FileText), hint: look.place };
    case "person":
      return { icon: "@", hint: look.hint };
  }
}
