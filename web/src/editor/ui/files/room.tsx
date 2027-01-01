import type { Node } from "@tiptap/pm/model";
import type { CSSProperties, ReactNode } from "react";

import { Button } from "@/ui";

import { focusText } from "../../focusText";
import { useCanEdit } from "../useCanEdit";
import { leaveOnEscape, type Reached } from "./controls";
import { type FileBlockKind, fileIdOf } from "./kinds";
import type { Fetched } from "../lazy";
import type { FileParts } from "./lazy";
import { plainName } from "./names";
import { storedShape, widthOf } from "./shape";

import "./room.css";

export const UNLOADED = "Pictures and files could not be loaded";

/** How far the fetching is of what will draw the block. */
type Coming = Exclude<Fetched<FileParts>["is"], "here">;

export interface UnloadedProps extends Reached {
  kind: FileBlockKind;
  node: Node;
  /** Whether the page has files at all. One without them shows the text of its blocks. */
  hasFiles: boolean;
  coming: Coming;
  again: () => void;
}

const textOf = (node: Node, name: string): string => {
  const text: unknown = node.attrs[name];
  return typeof text === "string" ? text : "";
};

type Look = "picture" | "choice" | "row";

/**
 * What the block is most likely drawn as a moment later, which is what room is kept for: a picture
 * that is named, the large button of a picture that is still to be chosen, or one row for
 * everything else.
 */
function lookOf({ kind, node, hasFiles }: UnloadedProps, mayEdit: boolean): Look {
  if (kind === "file" || !hasFiles) return "row";
  if (fileIdOf(node.attrs["fileId"]) !== null) return "picture";
  return mayEdit && textOf(node, "alt") === "" ? "choice" : "row";
}

/**
 * The room of a picture, as `Picture` takes it: as wide as its block says, and as high as the shape
 * says that was written when its file arrived. One that has no shape gets that of a photograph.
 */
function PictureRoom({ node, children }: { node: Node; children: ReactNode }) {
  const stored: unknown = node.attrs["width"];
  const isSized = typeof stored === "number";
  const shape = storedShape(node);
  const box: CSSProperties | undefined = shape
    ? {
        aspectRatio: `${shape.width} / ${shape.height}`,
        // No wider than it is, as a picture without a width of its own.
        ...(!isSized && { inlineSize: shape.width }),
      }
    : undefined;
  return (
    <div className="blk-figure-room">
      <div
        className="blk-figure"
        data-sized={isSized || undefined}
        data-unshaped={!shape || undefined}
        style={isSized ? { inlineSize: `${widthOf(stored)}%` } : undefined}
      >
        <div className="blk-picture" data-unloaded={children ? "" : undefined} style={box}>
          {children}
        </div>
      </div>
    </div>
  );
}

/** That nothing came, and the way to ask again. Whoever asks with the mouse goes on writing. */
function Notice({ coming, again, ...block }: Reached & Pick<UnloadedProps, "coming" | "again">) {
  return (
    <>
      <span className="blk-file-note">{UNLOADED}</span>
      <Button
        size="sm"
        className="blk-file-again"
        loading={coming === "retrying"}
        onKeyDown={leaveOnEscape(block)}
        onClick={(event) => {
          if (event.detail > 0) focusText(block.editor);
          again();
        }}
      >
        Try again
      </Button>
    </>
  );
}

/**
 * What stands in a block that holds a file until what draws it has been fetched: nothing but its
 * room, so that the text below does not move when the picture or the file takes its place. When
 * nothing could be fetched, as without a connection, the block says so and keeps its room.
 */
export function Unloaded(props: UnloadedProps) {
  const { kind, node, editor, getPos, coming, again } = props;
  const look = lookOf(props, useCanEdit(editor));
  const hasFailed = coming === "failed" || coming === "retrying";
  const notice = hasFailed && (
    <Notice editor={editor} getPos={getPos} coming={coming} again={again} />
  );
  if (look === "picture") return <PictureRoom node={node}>{notice}</PictureRoom>;
  if (look === "choice") return <div className="blk-file-empty">{notice}</div>;
  const text = textOf(node, kind === "file" ? "name" : "alt");
  return (
    <div className="blk-file-missing">
      {text !== "" && <bdi className="blk-file-name">{plainName(text)}</bdi>}
      {notice}
    </div>
  );
}
