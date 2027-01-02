import { ChevronDown, Info } from "lucide-react";
import type { CSSProperties, ReactNode } from "react";

import type { TextKind } from "@/api/types";
import { Icon, IconButton } from "@/ui";

import { ContentsLeaf, LEVELS } from "./contents";
import { InlineText } from "./inline";
import { FileLeaf, ImageLeaf, PageLeaf, TableLeaf, UnknownLeaf } from "./leaves";
import { type Card, LinkLeaf, type Playable } from "./link-leaves";
import type { Look } from "./looks";
import { type First, Shown } from "./shown";
import type { BlockSources, ReadBlock, ReadContent } from "./sources";

/**
 * A line of text. One that the editor shows as a preview or a player is its line here, with its words and
 * its link. Only a visitor is given a card or a player instead of such a line, which is a leaf.
 */
type TextContent = Exclude<Extract<ReadContent, { type: TextKind }>, Card | Playable>;
type LeafContent = Exclude<ReadContent, TextContent>;

/** A length in CSS that is a number: how deep a block is. */
type Depths = CSSProperties & { "--rb-indent": number; "--rb-frame-indent"?: number };

/** What every block is drawn with, whatever it holds: its depth, and its part of a frame. */
function rowProps(indent: number, look: Look) {
  const { frame } = look;
  const style: Depths = { "--rb-indent": indent };
  if (frame !== null) style["--rb-frame-indent"] = frame.indent;
  return {
    className: "rb-blk",
    style,
    "data-frame": frame?.kind,
    "data-frame-color": frame?.color ?? undefined,
    "data-frame-open": look.opensFrame ? "" : undefined,
    "data-frame-end": look.endsFrame ? "" : undefined,
  };
}

/** The box of a to-do. Nobody can tick it here, so it is a picture with a name. */
function Check({ done }: { done: boolean }) {
  return (
    <span
      role="img"
      aria-label={done ? "Done" : "Not done"}
      data-done={done ? "" : undefined}
      className="rb-check"
    >
      <svg viewBox="0 0 24 24" aria-hidden="true" className="size-full">
        <path
          d="m5 12.5 4.5 4.5L19 7.5"
          fill="none"
          stroke="currentColor"
          strokeWidth="3"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      </svg>
    </span>
  );
}

/**
 * A toggle or a heading that a reader can fold, with the blocks below it. It is the reader's own, as it is each
 * person's own in the editor: nothing is stored, and every toggle begins open.
 */
export interface Fold {
  isOpen: boolean;
  turn: () => void;
}

/**
 * The mark of a toggle. With something to fold it is a button, named as the one in the editor.
 * Without, as where two versions are compared and a change must not be folded away, it is a mark.
 */
function Twist({ fold }: { fold: Fold | undefined }) {
  if (fold === undefined) {
    return (
      <span aria-hidden="true" className="rb-twist">
        <Icon icon={ChevronDown} />
      </span>
    );
  }
  return (
    <IconButton
      size="sm"
      icon={ChevronDown}
      label="Show what is below"
      aria-expanded={fold.isOpen}
      onClick={fold.turn}
      className="rb-twist"
    />
  );
}

/** What stands in front of the text of a block, for the kinds that have something there. */
function mark(content: TextContent, fold: Fold | undefined): ReactNode {
  switch (content.type) {
    case "todo":
      return <Check done={content.state === "done"} />;
    case "toggle":
      return <Twist fold={fold} />;
    case "callout":
      return (
        <span aria-hidden="true" className="rb-icon">
          {content.icon ?? <Icon icon={Info} size="lg" />}
        </span>
      );
    case "paragraph":
    case "heading":
    case "bulleted":
    case "numbered":
    case "quote":
    case "link_preview":
    case "embed":
      return null;
  }
}

/** What the element of a text block says about its kind, for the stylesheet and a screen reader. */
function kindProps(content: TextContent, indent: number, look: Look) {
  const level = content.type === "heading" ? LEVELS[content.level] : null;
  return {
    "data-kind": content.type,
    "data-level": level ?? undefined,
    "data-color": content.type === "callout" ? content.color : undefined,
    "data-done": content.type === "todo" && content.state === "done" ? "" : undefined,
    "data-number": look.number ?? undefined,
    // The mark of a bulleted item says how deep it is, three marks in turn.
    "data-depth": content.type === "bulleted" ? indent % 3 : undefined,
  };
}

interface TextRowProps {
  content: TextContent;
  indent: number;
  look: Look;
  sources: BlockSources;
  fold: Fold | undefined;
}

function TextRow({ content, indent, look, sources, fold }: TextRowProps) {
  const level = content.type === "heading" ? LEVELS[content.level] : null;
  // Below the title of the page, which is the first heading of whatever shows the blocks.
  const heading = level !== null && { role: "heading", "aria-level": level + 1 };
  return (
    // The side a block begins on follows its own first letter.
    <div {...rowProps(indent, look)} {...kindProps(content, indent, look)} dir="auto">
      {mark(content, fold)}
      <div className="rb-text" {...heading}>
        <InlineText text={content.text} sources={sources} />
      </div>
      {level !== null && fold !== undefined && <Twist fold={fold} />}
    </div>
  );
}

function leaf(content: LeafContent, sources: BlockSources, first: First): ReactNode {
  switch (content.type) {
    case "code":
    case "html":
      return <Shown content={content} sources={sources} first={first} />;
    case "divider":
      return <hr className="rb-divider" />;
    case "contents":
      return <ContentsLeaf />;
    case "image":
      return <ImageLeaf content={content} sources={sources} />;
    case "file":
      return <FileLeaf content={content} sources={sources} />;
    // Where a page is only read, the rows are behind a link.
    case "database":
    case "page_link":
      return <PageLeaf content={content} sources={sources} />;
    case "link_preview":
    case "embed":
      return <LinkLeaf content={content} sources={sources} />;
    case "table":
      return <TableLeaf content={content} sources={sources} />;
    case "unsupported":
      return <UnknownLeaf content={content} sources={sources} />;
  }
}

export interface BlockViewProps {
  block: ReadBlock;
  /** From `looksOf` over the text the block is in, or `ALONE`. */
  look: Look;
  sources: BlockSources;
  /**
   * What a diagram or an HTML block is at first: what it shows, unless whoever compares two texts
   * says that it is different in them (`"source"`).
   */
  first?: First;
  /** For a toggle or a heading with blocks below it that the reader can fold. Without it, it is always open. */
  fold?: Fold | undefined;
}

/**
 * One block of a page, to read. It has no editor behind it and needs none of its code: it is drawn
 * from the block as the server gives it.
 */
export function BlockView({ block, look, sources, first = "shown", fold }: BlockViewProps) {
  const { content, indent } = block;
  // Code, HTML and a block that is not known have their text as it was typed, without marks.
  const isTyped =
    content.type === "code" || content.type === "html" || content.type === "unsupported";
  if (!("text" in content) || isTyped) {
    return (
      <div {...rowProps(indent, look)} data-kind={content.type}>
        {leaf(content, sources, first)}
      </div>
    );
  }
  return <TextRow content={content} indent={indent} look={look} sources={sources} fold={fold} />;
}
