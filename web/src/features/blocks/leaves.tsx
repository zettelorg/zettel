import { File as FileIcon } from "lucide-react";
import { type ReactNode, useState } from "react";

import type { FileId } from "@/api/types";
import { hasLongSigns } from "@/lib/long-signs";
import { Icon } from "@/ui";

import { InlineText, PageName } from "./inline";
import { ScrollStop } from "./scroll-stop";
import { later, useLater } from "./later";
import type { BlockSources, ReadCell, ReadContent } from "./sources";

export type Of<Type extends ReadContent["type"]> = Extract<ReadContent, { type: Type }>;

export interface LeafProps<Type extends ReadContent["type"]> {
  content: Of<Type>;
  sources: BlockSources;
}

interface CodeLeafProps extends LeafProps<"code"> {
  /** The same text in pieces, from whoever has coloured it. */
  code?: ReactNode;
  /** What stands above it: its language, and whatever else there is to say of it. */
  above?: string | null;
}

/**
 * Code as it was typed, with its language above it. A line that is longer than its block goes on, and
 * the block scrolls sideways, unless whoever wrote the page chose to have such lines broken.
 */
export function CodeLeaf({
  content,
  code = content.text,
  above = content.language,
}: CodeLeafProps) {
  const scrolls = content.long_lines !== "wrap";
  return (
    <div className="rb-code" data-long-signs={hasLongSigns(content.text) ? "" : undefined}>
      {above !== null && <div className="rb-code-language">{above}</div>}
      <pre dir="ltr" data-scrolls={scrolls ? "" : undefined}>
        {scrolls && <ScrollStop label="Code. The arrow keys scroll it." />}
        <code>{code}</code>
      </pre>
    </div>
  );
}

const NO_PICTURE = "This picture is not here";
const NO_FILE = "This file is not here";

function Missing({ icon, words }: { icon: typeof FileIcon | undefined; words: string }) {
  return (
    <div className="rb-file" data-missing="">
      {icon && <Icon icon={icon} />}
      {words}
    </div>
  );
}

function addressOfFile(
  id: FileId | null,
  sources: BlockSources,
  disposition: "inline" | "attachment",
): string | null {
  return id === null ? null : sources.file(id, disposition);
}

const noPicture = later(() => import("./no-picture"));

/** The words are there at once, and the sign before them as soon as it has come. */
function MissingPicture() {
  return <Missing icon={useLater(noPicture)?.sign} words={NO_PICTURE} />;
}

/**
 * A picture, as wide as its share of the line says, and where on the line it says. One that was never uploaded, that this reader
 * cannot have, or that does not load says so in its place.
 */
export function ImageLeaf({ content, sources }: LeafProps<"image">) {
  const [failed, setFailed] = useState(false);
  const address = addressOfFile(content.file_id, sources, "inline");
  if (address === null || failed) return <MissingPicture />;
  const { width } = content;
  return (
    <figure
      className="rb-figure"
      data-sized={width === null ? undefined : ""}
      data-align={content.align}
      style={width === null ? undefined : { inlineSize: `${width}%` }}
    >
      <img
        src={address}
        alt={content.alt}
        loading="lazy"
        decoding="async"
        className="rb-picture"
        onError={() => setFailed(true)}
      />
    </figure>
  );
}

const player = later(() => import("@/ui/media/Player"));

/** What plays a film or a sound. Without it there is the link that saves the file. */
function Played(props: { kind: "audio" | "video"; src: string; name: string }) {
  const here = useLater(player);
  return here && <here.Player {...props} />;
}

/** A file, as a link that saves it, and above it what plays it if it is a film or a sound. */
export function FileLeaf({ content, sources }: LeafProps<"file">) {
  const address = addressOfFile(content.file_id, sources, "attachment");
  if (address === null) return <Missing icon={FileIcon} words={NO_FILE} />;
  const link = (
    <a href={address} download={content.name} className="rb-file">
      <Icon icon={FileIcon} className="text-ink-muted" />
      <bdi className="min-w-0 truncate font-medium">{content.name}</bdi>
    </a>
  );
  const kind = content.file_id && sources.kind(content.file_id);
  const playable = addressOfFile(content.file_id, sources, "inline");
  if (playable === null || (kind !== "audio" && kind !== "video")) return link;
  return (
    <div className="min-w-0 flex-1">
      <Played kind={kind} src={playable} name={content.name} />
      {link}
    </div>
  );
}

export function PageLeaf({ content, sources }: LeafProps<"page_link">) {
  return <PageName page={content.page_id} sources={sources} className="rb-page" />;
}

function Cell({ cell, sources }: { cell: ReadCell; sources: BlockSources }) {
  const Tag = cell.kind === "header" ? "th" : "td";
  return (
    <Tag colSpan={cell.columns} rowSpan={cell.rows} dir="auto">
      <InlineText text={cell.text} sources={sources} />
    </Tag>
  );
}

/** The rows of a table, each as its cells. */
const rowsOf = (content: Of<"table">): readonly (readonly ReadCell[])[] =>
  content.rows.map(({ cells }) => cells);

/** A table in a box of its own, which scrolls sideways where the table is wider than the page. */
export function TableLeaf({ content, sources }: LeafProps<"table">) {
  return (
    <div className="rb-table" data-scrolls="">
      <ScrollStop label="Table. The arrow keys scroll it." />
      <table>
        <tbody>
          {rowsOf(content).map((cells, at) => (
            <tr key={at}>
              {cells.map((cell, column) => (
                <Cell key={column} cell={cell} sources={sources} />
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/**
 * A block that this version of the app does not know: its text, and that it is more than that. A
 * visitor is not told what the block is called.
 */
export function UnknownLeaf({ content }: LeafProps<"unsupported">) {
  const named = "name" in content ? ` (${content.name})` : "";
  return (
    <div className="rb-unknown">
      <span className="block text-xs text-ink-muted">
        A block that this version of Zettel cannot show{named}. Its text:
      </span>
      {content.text}
    </div>
  );
}
