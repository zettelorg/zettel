import { FileText } from "lucide-react";
import type { ReactNode } from "react";

import type { Inline, Mark, PageId } from "@/api/types";
import { Icon } from "@/ui";

import { addressOf } from "./address";
import type { BlockSources } from "./sources";

export const UNTITLED = "Untitled";
/** What stands for a page that this reader may not open. Its title would tell them of it. */
export const UNREADABLE = "Page";
/** What stands for a person whose name this reader may not know. */
const SOMEBODY = "somebody";

interface PageNameProps {
  page: PageId;
  sources: BlockSources;
  className: string;
}

/** The icon and the title of a page, as a link to it for a reader who may open it. */
export function PageName({ page, sources, className }: PageNameProps) {
  const found = sources.page(page);
  const icon = (
    <span aria-hidden="true" className="rb-page-icon">
      {found?.icon ?? <Icon icon={FileText} size="sm" className="inline" />}
    </span>
  );
  if (found === null) {
    return (
      <span data-unreadable="" className={className}>
        {icon}
        {UNREADABLE}
      </span>
    );
  }
  return (
    <a href={found.href} className={className}>
      {icon}
      <bdi>{found.title || UNTITLED}</bdi>
    </a>
  );
}

function linked(href: string, inner: ReactNode, sources: BlockSources): ReactNode {
  const address = addressOf(href, sources);
  // A link that leads nowhere for this reader is its words.
  if (address === null) return inner;
  const outside = address.isOutside && { target: "_blank", rel: "noopener noreferrer nofollow" };
  return (
    <a href={address.href} {...outside}>
      {inner}
    </a>
  );
}

/** One mark around what the marks before it made. */
function marked(mark: Mark, inner: ReactNode, sources: BlockSources): ReactNode {
  switch (mark.type) {
    case "bold":
      return <strong>{inner}</strong>;
    case "italic":
      return <em>{inner}</em>;
    case "underline":
      return <u>{inner}</u>;
    case "strike":
      return <s>{inner}</s>;
    case "code":
      return <code>{inner}</code>;
    case "link":
      return linked(mark.href, inner, sources);
    case "color":
      return (
        <span data-text={mark.text ?? undefined} data-background={mark.background ?? undefined}>
          {inner}
        </span>
      );
    // Where a comment is said by the comments themselves, which this does not draw.
    case "comment":
      return inner;
  }
}

function Piece({ piece, sources }: { piece: Inline; sources: BlockSources }) {
  switch (piece.type) {
    case "text":
      return piece.marks.reduce<ReactNode>(
        (inner, mark) => marked(mark, inner, sources),
        piece.text,
      );
    case "line_break":
      return <br />;
    case "mention":
      return (
        <span className="rb-mention">
          @<bdi>{sources.person(piece.user_id) ?? SOMEBODY}</bdi>
        </span>
      );
    case "page_link":
      return <PageName page={piece.page_id} sources={sources} className="rb-page-link" />;
  }
}

/** A line of text with its marks, mentions and links to pages. */
export function InlineText({ text, sources }: { text: readonly Inline[]; sources: BlockSources }) {
  // The pieces of a stored text have no names, and their order never changes while it is shown.
  return text.map((piece, at) => <Piece key={at} piece={piece} sources={sources} />);
}
