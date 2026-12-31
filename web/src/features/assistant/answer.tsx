import { Link } from "@tanstack/react-router";
import { createContext, Fragment, use, type ReactNode } from "react";

import { pageRef } from "@/api/page-ref";
import type {
  AiBlock,
  AiContent,
  AiInline,
  AiMark,
  AiSource,
  AiTableCell,
  HeadingLevel,
} from "@/api/types";
import { useWorkspace } from "@/app/session";

/** The pages that an answer can name, by their numbers. */
const Sources = createContext<ReadonlyMap<number, AiSource>>(new Map());

const markOf: Record<AiMark, (inside: ReactNode) => ReactNode> = {
  bold: (inside) => <strong className="font-semibold">{inside}</strong>,
  italic: (inside) => <em>{inside}</em>,
  strike: (inside) => <s>{inside}</s>,
  code: (inside) => <code>{inside}</code>,
};

/** The mark of a page behind what is from it. One that the reader cannot open says only that. */
function Cite({ number }: { number: number }) {
  const { slug } = useWorkspace();
  const page = use(Sources).get(number)?.page;
  if (page === undefined) return null;
  if (page.kind === "hidden") {
    return (
      <span className="as-cite" title="A page that you cannot open">
        {number}
      </span>
    );
  }
  const title = page.title === "" ? "Untitled" : page.title;
  return (
    <Link
      to="/w/$slug/p/$pageRef"
      params={{ slug, pageRef: pageRef(page) }}
      title={title}
      aria-label={`Source ${String(number)}: ${title}`}
      className="as-cite"
    >
      {number}
    </Link>
  );
}

function Piece({ inline }: { inline: AiInline }) {
  switch (inline.type) {
    case "text":
      return inline.marks.reduce<ReactNode>((inside, mark) => markOf[mark](inside), inline.text);
    case "line_break":
      return <br />;
    case "cite":
      return <Cite number={inline.number} />;
  }
}

function Line({ text }: { text: readonly AiInline[] }) {
  // Nothing in an answer has a name of its own, and it only grows at its end.
  return text.map((inline, at) => <Piece key={at} inline={inline} />);
}

/** Below the title of the panel, however large the model wanted it. */
const headings: Record<HeadingLevel, string> = {
  one: "text-base font-semibold",
  two: "text-base font-semibold",
  three: "text-sm font-semibold",
};

function Cell({ cell }: { cell: AiTableCell }) {
  const Kind = cell.kind === "header" ? "th" : "td";
  return (
    <Kind
      colSpan={cell.columns}
      rowSpan={cell.rows}
      className="border border-line px-2 py-1 text-left align-top"
    >
      <Line text={cell.text} />
    </Kind>
  );
}

const bullet = (sign: string, text: readonly AiInline[]) => (
  <p className="flex gap-2">
    <span aria-hidden="true" className="shrink-0 text-ink-muted">
      {sign}
    </span>
    <span className="min-w-0 flex-1">
      <Line text={text} />
    </span>
  </p>
);

/**
 * One block. Everything in it is drawn as the characters that it is: the types have no address, and
 * nothing here makes one of a text, so an answer loads nothing and leads nowhere but to its pages.
 */
function Content({ content, number }: { content: AiContent; number: number }) {
  switch (content.type) {
    case "paragraph":
      return (
        <p>
          <Line text={content.text} />
        </p>
      );
    case "heading":
      return (
        <p role="heading" aria-level={4} className={headings[content.level]}>
          <Line text={content.text} />
        </p>
      );
    case "bulleted":
      return bullet("•", content.text);
    case "numbered":
      return bullet(`${String(number)}.`, content.text);
    case "todo":
      return bullet(content.state === "done" ? "☑" : "☐", content.text);
    case "quote":
      return (
        <blockquote>
          <Line text={content.text} />
        </blockquote>
      );
    case "code":
      return (
        <pre className="overflow-x-auto rounded-sm bg-sunken p-2 font-mono text-xs">
          {content.text}
        </pre>
      );
    case "divider":
      return <hr className="border-line" />;
    case "table":
      return (
        <div className="overflow-x-auto">
          <table className="border-collapse text-xs">
            <tbody>
              {content.rows.map((row, at) => (
                <tr key={at}>
                  {row.cells.map((cell, place) => (
                    <Cell key={place} cell={cell} />
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      );
  }
}

/** The number of each item of a list: its own if it says one, or the one after the item before. */
export function numbersOf(blocks: readonly AiBlock[]): number[] {
  const last = new Map<number, number>();
  return blocks.map(({ indent, content }) => {
    // What is further in begins anew below the next item.
    for (const deeper of [...last.keys()]) if (deeper > indent) last.delete(deeper);
    if (content.type !== "numbered") {
      last.delete(indent);
      return 0;
    }
    const number = content.start ?? (last.get(indent) ?? 0) + 1;
    last.set(indent, number);
    return number;
  });
}

/** How far in a block is drawn at most, so that something of it fits into the panel. */
const DEEPEST = 6;

export interface AnswerProps {
  blocks: readonly AiBlock[];
  sources: readonly AiSource[];
}

/** What a model wrote. */
export function Answer({ blocks, sources }: AnswerProps) {
  const numbers = numbersOf(blocks);
  const byNumber = new Map(sources.map((source) => [source.number, source]));
  return (
    <Sources value={byNumber}>
      <div className="as-answer">
        {blocks.map(({ indent, content }, at) => (
          <Fragment key={at}>
            <div style={{ marginInlineStart: `${String(Math.min(indent, DEEPEST) * 1.1)}rem` }}>
              <Content content={content} number={numbers[at] ?? 1} />
            </div>
          </Fragment>
        ))}
      </div>
    </Sources>
  );
}

const citesIn = (value: unknown): number[] => {
  if (Array.isArray(value)) return value.flatMap(citesIn);
  if (typeof value !== "object" || value === null) return [];
  const inside = Object.values(value).flatMap(citesIn);
  return "type" in value &&
    value.type === "cite" &&
    "number" in value &&
    typeof value.number === "number"
    ? [value.number, ...inside]
    : inside;
};

/** The numbers of the pages that an answer names. */
export const citedIn = (blocks: readonly AiBlock[]): ReadonlySet<number> =>
  new Set(citesIn(blocks));
