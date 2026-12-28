import { ChevronDown, Info } from "lucide-react";
import type { CSSProperties, ReactNode } from "react";

import type { HeadingLevel, TextKind } from "@/api/types";
import { Icon } from "@/ui";

import { InlineText } from "./inline";
import { CodeLeaf, FileLeaf, ImageLeaf, PageLeaf, TableLeaf, UnknownLeaf } from "./leaves";
import { LinkLeaf, PreviewLeaf } from "./link-leaves";
import type { Look } from "./looks";
import type { BlockSources, ReadBlock, ReadContent } from "./sources";

/** A line with words of its own. One that shows a link has none: it is a leaf. */
type TextContent = Extract<ReadContent, { type: Exclude<TextKind, "link_preview" | "embed"> }>;
type LeafContent = Exclude<ReadContent, TextContent>;

/** A length in CSS that is a number: how deep a block is. */
type Depths = CSSProperties & { "--rb-indent": number; "--rb-frame-indent"?: number };

const LEVELS: Record<HeadingLevel, number> = { one: 1, two: 2, three: 3 };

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

/** What stands in front of the text of a block, for the kinds that have something there. */
function mark(content: TextContent): ReactNode {
  switch (content.type) {
    case "todo":
      return <Check done={content.state === "done"} />;
    // Always open: what is below a toggle is part of what the page said.
    case "toggle":
      return (
        <span aria-hidden="true" className="rb-twist">
          <Icon icon={ChevronDown} />
        </span>
      );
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
}

function TextRow({ content, indent, look, sources }: TextRowProps) {
  const level = content.type === "heading" ? LEVELS[content.level] : null;
  // Below the title of the page, which is the first heading of whatever shows the blocks.
  const heading = level !== null && { role: "heading", "aria-level": level + 1 };
  return (
    // The side a block begins on follows its own first letter.
    <div {...rowProps(indent, look)} {...kindProps(content, indent, look)} dir="auto">
      {mark(content)}
      <div className="rb-text" {...heading}>
        <InlineText text={content.text} sources={sources} />
      </div>
    </div>
  );
}

function leaf(content: LeafContent, sources: BlockSources): ReactNode {
  switch (content.type) {
    case "code":
      return <CodeLeaf content={content} sources={sources} />;
    case "html":
      // Its source. Nothing of it is drawn here.
      return (
        <CodeLeaf
          content={{ type: "code", language: "html", text: content.text }}
          sources={sources}
        />
      );
    case "divider":
      return <hr className="rb-divider" />;
    case "image":
      return <ImageLeaf content={content} sources={sources} />;
    case "file":
      return <FileLeaf content={content} sources={sources} />;
    case "page_link":
      return <PageLeaf content={content} sources={sources} />;
    case "link_preview":
      return <PreviewLeaf content={content} sources={sources} />;
    // The link, and no frame: nothing of another site is loaded for somebody who only reads.
    case "embed":
      return <LinkLeaf href={content.href} sources={sources} />;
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
}

/**
 * One block of a page, to read. It has no editor behind it and needs none of its code: it is drawn
 * from the block as the server gives it.
 */
export function BlockView({ block, look, sources }: BlockViewProps) {
  const { content, indent } = block;
  // Code, HTML and a block that is not known have their text as it was typed, without marks.
  const isTyped =
    content.type === "code" || content.type === "html" || content.type === "unsupported";
  if (!("text" in content) || isTyped) {
    return (
      <div {...rowProps(indent, look)} data-kind={content.type}>
        {leaf(content, sources)}
      </div>
    );
  }
  return <TextRow content={content} indent={indent} look={look} sources={sources} />;
}
