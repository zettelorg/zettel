import { ExternalLink, FileText } from "lucide-react";
import type { ReactNode } from "react";

import type { PageId } from "@/api/types";
import { together } from "@/lib/together";
import { Icon } from "@/ui";

import { addressOf, fileAddress, pageAddress } from "./address";
import { FormulaText } from "./formula";
import type { BlockSources, ReadInline, ReadMark } from "./sources";

export const UNTITLED = "Untitled";
/** What stands for a page that this reader may not open. Its title would tell them of it. */
export const UNREADABLE = "Page";
/** What stands for a page that a public link does not show: a visitor is not even given its id. */
export const NOT_SHARED = "a page that is not shared here";
/** What stands for a person whose name this reader may not know. */
const SOMEBODY = "somebody";

/** What a page is called for this reader. `null` is one of which a visitor is told nothing. */
export function pageName(page: PageId | null, sources: BlockSources): string {
  if (page === null) return NOT_SHARED;
  const found = sources.page(page);
  return found === null ? UNREADABLE : found.title || UNTITLED;
}

interface PageNameProps {
  /** `null` for a page of which a visitor is told nothing. */
  page: PageId | null;
  sources: BlockSources;
  className: string;
}

/** The icon and the title of a page, as a link to it for a reader who may open it. */
export function PageName({ page, sources, className }: PageNameProps) {
  const found = page === null ? null : sources.page(page);
  const icon = (
    <span aria-hidden="true" className="rb-page-icon">
      {found?.icon ?? <Icon icon={found?.sign ?? FileText} size="sm" className="inline" />}
    </span>
  );
  if (found === null) {
    return (
      <span data-unreadable="" className={className}>
        {icon}
        {pageName(page, sources)}
      </span>
    );
  }
  return (
    <a href={found.href} className={className}>
      {icon}
      <bdi>{pageName(page, sources)}</bdi>
    </a>
  );
}

/** A link into this server: to a page or a file that the reader may have, or else its words. */
const within = (href: string | null, inner: ReactNode): ReactNode =>
  href === null ? inner : <a href={href}>{inner}</a>;

/**
 * The sign on a link that leaves this site, for a reader who is told: the one that "Open in new
 * tab" has in the app, and for a screen reader the host, which the words of a link need not say.
 */
function Leaves({ host }: { host: string }) {
  return (
    <>
      <Icon icon={ExternalLink} size="xs" className="rb-leaves" />
      <span className="sr-only"> (leaves this site for {host})</span>
    </>
  );
}

/** What a link to that address is drawn as for this reader: a link, or only its words. */
export function linked(href: string, inner: ReactNode, sources: BlockSources): ReactNode {
  const address = addressOf(href, sources);
  // A link that leads nowhere for this reader is its words.
  if (address === null) return inner;
  const outside = address.isOutside && { target: "_blank", rel: "noopener noreferrer nofollow" };
  return (
    <a href={address.href} {...outside}>
      {inner}
      {address.leavesFor !== null && <Leaves host={address.leavesFor} />}
    </a>
  );
}

/** One mark around what the marks before it made. */
function marked(mark: ReadMark, inner: ReactNode, sources: BlockSources): ReactNode {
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
    // The words themselves are drawn as what they say.
    case "math":
      return inner;
    case "link":
      return linked(mark.href, inner, sources);
    // For a visitor a link to a page or a file is no address: the server has looked it up.
    case "page":
      return within(pageAddress(mark.page_id, sources), inner);
    case "file":
      return within(fileAddress(mark.file_id, sources), inner);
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

/** Whom a mention names: by account for a member, by the place of the name for a visitor. */
export function mentioned(
  piece: Extract<ReadInline, { type: "mention" }>,
  sources: BlockSources,
): string {
  if ("user_id" in piece) return sources.person(piece.user_id) ?? SOMEBODY;
  return (piece.person === null ? null : sources.mentioned(piece.person)) ?? SOMEBODY;
}

const marksOf = (piece: ReadInline): readonly ReadMark[] =>
  piece.type === "text" ? piece.marks : [];
const isFormula = (piece: ReadInline): boolean =>
  marksOf(piece).some(({ type }) => type === "math");

/**
 * The pieces of one formula, with the marks that all of them have: one that is bold in the middle is stored as three,
 * which are no formulas by themselves.
 */
function WholeFormula({
  pieces,
  sources,
}: {
  pieces: readonly ReadInline[];
  sources: BlockSources;
}) {
  const source = pieces.map((piece) => (piece.type === "text" ? piece.text : "")).join("");
  const [first = [], ...others] = pieces.map((piece) => marksOf(piece));
  const isIn = (mark: ReadMark, marks: readonly ReadMark[]) =>
    marks.some((one) => JSON.stringify(one) === JSON.stringify(mark));
  return first
    .filter((mark) => others.every((marks) => isIn(mark, marks)))
    .reduce<ReactNode>(
      (inner, mark) => marked(mark, inner, sources),
      <FormulaText source={source} />,
    );
}

function Piece({ piece, sources }: { piece: ReadInline; sources: BlockSources }) {
  switch (piece.type) {
    case "text":
      return marksOf(piece).reduce<ReactNode>(
        (inner, mark) => marked(mark, inner, sources),
        piece.text,
      );
    case "line_break":
      return <br />;
    case "mention":
      return (
        <span className="rb-mention">
          @<bdi>{mentioned(piece, sources)}</bdi>
        </span>
      );
    case "page_link":
      return <PageName page={piece.page_id} sources={sources} className="rb-page-link" />;
  }
}

/** A line of text with its marks, mentions and links to pages. */
export function InlineText({
  text,
  sources,
}: {
  text: readonly ReadInline[];
  sources: BlockSources;
}) {
  // The pieces of a stored text have no names, and their order never changes while it is shown.
  return together(text, isFormula).map((pieces, at) => {
    const [piece] = pieces;
    if (piece === undefined) return null;
    return isFormula(piece) ? (
      <WholeFormula key={at} pieces={pieces} sources={sources} />
    ) : (
      <Piece key={at} piece={piece} sources={sources} />
    );
  });
}
