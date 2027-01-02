import { File, Image as ImageIcon, Square, SquareCheck } from "lucide-react";
import type { ReactNode } from "react";

import type { Block, BlockContent, HeadingLevel, Inline, Mark } from "@/api/types";
import { cx, Icon, tagFills, VisuallyHidden } from "@/ui";

import { CONTENTS, headingLevels, numbers, type LineContent, type Names } from "./text";

/** How a piece of text looks. A comment and a colour are not drawn here: the words are what count. */
const markClasses: Partial<Record<Mark["type"], string>> = {
  bold: "font-semibold",
  italic: "italic",
  underline: "underline underline-offset-[3px]",
  strike: "line-through",
  code: "rounded-xs bg-sunken px-1 font-mono text-code",
  // Its source, which is what there is to recover.
  math: "font-mono text-code",
  // To read where it leads, not to follow: nothing leaves a page that is being recovered.
  link: "underline decoration-line-strong underline-offset-[3px]",
};

function Piece({ piece, names }: { piece: Inline; names: Names }) {
  switch (piece.type) {
    case "text":
      return (
        <span className={cx(...piece.marks.map(({ type }) => markClasses[type]))}>
          {piece.text}
        </span>
      );
    case "line_break":
      return <br />;
    case "mention":
      return <span className="text-ink-muted">@somebody</span>;
    case "page_link":
      return <PageName title={names.title(piece.page_id)} />;
  }
}

function PageName({ title }: { title: string | null }) {
  if (title === null) return <span className="text-ink-muted">a page that you cannot open</span>;
  return (
    <bdi className="underline decoration-line-strong underline-offset-[3px]">
      {title === "" ? "Untitled" : title}
    </bdi>
  );
}

function Line({ text, names }: { text: readonly Inline[]; names: Names }) {
  // An empty line keeps its height, as it does on the page.
  if (text.length === 0) return <br />;
  return text.map((piece, at) => <Piece key={at} piece={piece} names={names} />);
}

const headings: Record<HeadingLevel, string> = {
  one: "mt-5 text-h1 leading-tight font-semibold tracking-title",
  two: "mt-4 text-h2 leading-tight font-semibold tracking-title",
  three: "mt-3 text-h3 leading-tight font-semibold",
};

/** A line with a mark before it: a bullet, a number, a box. */
function Marked({ mark, children }: { mark: ReactNode; children: ReactNode }) {
  return (
    <div className="flex gap-2">
      <span
        aria-hidden="true"
        className="flex h-[1.65em] w-5 shrink-0 items-center justify-end text-ink-muted tabular-nums"
      >
        {mark}
      </span>
      <div className="min-w-0 flex-1">{children}</div>
    </div>
  );
}

/** Something that is not text, by its name. */
function Named({ icon, children }: { icon: typeof File; children: ReactNode }) {
  return (
    <div className="flex items-center gap-2 rounded-sm bg-sunken px-2.5 py-1.5 text-sm text-ink-muted">
      <Icon icon={icon} />
      <span className="min-w-0 wrap-anywhere">{children}</span>
    </div>
  );
}

interface LineProps {
  content: LineContent;
  /** The number of an item of a numbered list. */
  number: number;
  /** The level of a heading in the outline of the page that shows it. */
  level: number;
  names: Names;
}

/** A block that is a line of text, drawn as its kind. */
function LineBlock({ content, number, level, names }: LineProps) {
  const line = <Line text={content.text} names={names} />;
  switch (content.type) {
    // A link that is shown as a preview or a player is its line: nothing here leads anywhere.
    case "paragraph":
    case "toggle":
    case "link_preview":
    case "embed":
      return <p>{line}</p>;
    case "heading":
      return (
        <p role="heading" aria-level={level} className={headings[content.level]}>
          {line}
        </p>
      );
    case "bulleted":
      return (
        <Marked
          mark={<span className="inline-block size-1.5 rounded-full bg-current align-middle" />}
        >
          {line}
        </Marked>
      );
    case "numbered":
      return <Marked mark={`${number}.`}>{line}</Marked>;
    case "todo":
      return (
        <Marked mark={<Icon icon={content.state === "done" ? SquareCheck : Square} />}>
          <VisuallyHidden>{content.state === "done" ? "Done: " : "To do: "}</VisuallyHidden>
          <span className={content.state === "done" ? "text-ink-muted line-through" : undefined}>
            {line}
          </span>
        </Marked>
      );
    case "quote":
      return (
        <blockquote className="rounded-sm bg-sunken px-3 py-1.5 text-ink-muted italic">
          {line}
        </blockquote>
      );
    case "callout":
      return (
        <div className={cx("flex gap-2 rounded-md px-3 py-2", tagFills[content.color])}>
          {content.icon !== null && <span aria-hidden="true">{content.icon}</span>}
          <div className="min-w-0 flex-1">{line}</div>
        </div>
      );
  }
}

interface ContentProps {
  content: BlockContent;
  number: number;
  level: number;
  names: Names;
}

/** A block of any kind. What is no text is named, or drawn as plainly as it can be. */
function Content({ content, number, level, names }: ContentProps) {
  // The source of HTML, as code: nothing runs in a page that is only looked at.
  if (content.type === "code" || content.type === "html") {
    return (
      <pre className="overflow-x-auto rounded-md bg-sunken px-3 py-2 font-mono text-code whitespace-pre">
        {content.text}
      </pre>
    );
  }
  if (content.type === "unsupported") return <p className="text-ink-muted">{content.text}</p>;
  if (content.type === "divider") return <hr className="my-2 border-line" />;
  if (content.type === "contents") return <p className="text-ink-muted">{CONTENTS}</p>;
  if (content.type === "image") {
    return <Named icon={ImageIcon}>Picture{content.alt === "" ? "" : `: ${content.alt}`}</Named>;
  }
  if (content.type === "file") return <Named icon={File}>File: {content.name}</Named>;
  if (content.type === "page_link" || content.type === "database") {
    return (
      <p>
        <PageName title={names.title(content.page_id)} />
      </p>
    );
  }
  if (content.type === "table") return <Table rows={content.rows} names={names} />;
  return <LineBlock content={content} number={number} level={level} names={names} />;
}

type Rows = Extract<BlockContent, { type: "table" }>["rows"];

function Table({ rows, names }: { rows: Rows; names: Names }) {
  return (
    <div className="overflow-x-auto">
      <table className="border-collapse text-base">
        <tbody>
          {rows.map(({ cells }, at) => (
            <tr key={at}>
              {cells.map(({ kind, columns, rows: span, text }, column) => {
                const Cell = kind === "header" ? "th" : "td";
                return (
                  <Cell
                    key={column}
                    colSpan={columns}
                    rowSpan={span}
                    className={cx(
                      "border border-line px-2.5 py-1 text-start align-top",
                      kind === "header" && "bg-sunken font-semibold",
                    )}
                  >
                    <Line text={text} names={names} />
                  </Cell>
                );
              })}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

export interface PreviewProps {
  blocks: readonly Block[];
  /** The level of the heading that the version is shown under. */
  under: number;
  names: Names;
  /** What this is, for a screen reader: "The page as it was on …". */
  label: string;
}

/**
 * The blocks of a page, to read and not to change: its words, in the order and the kind of line
 * they had. Pictures and files are named instead of drawn, since their bytes are not part of a
 * version of the text.
 */
export function Preview({ blocks, under, names, label }: PreviewProps) {
  const numbered = numbers(blocks);
  const levels = headingLevels(blocks, under);
  if (blocks.length === 0) {
    return <p className="text-base text-ink-muted">This version of the page is empty.</p>;
  }
  return (
    <div
      role="group"
      aria-label={label}
      dir="auto"
      className="flex flex-col gap-1.5 text-body leading-body wrap-anywhere whitespace-pre-wrap"
    >
      {blocks.map(({ id, indent, content }, at) => (
        // Nested in by a step a level, as on the page, and never by more than half the width: a
        // block 32 levels deep is still read on a phone.
        <div key={id ?? at} style={{ paddingInlineStart: `min(${indent * 1.5}rem, 50%)` }}>
          <Content
            content={content}
            number={numbered[at] ?? 1}
            level={levels[at] ?? under + 1}
            names={names}
          />
        </div>
      ))}
    </div>
  );
}
