import type { Editor } from "@tiptap/core";
import { NodeSelection } from "@tiptap/pm/state";
import { RefreshCw, X } from "lucide-react";
import type { KeyboardEvent, ReactNode } from "react";

import { Button, Icon } from "@/ui";

import { idOf } from "../../flat/model";
import type { BlockPartProps } from "../blocks/portals";
import { useStore } from "../store";
import type { FilesContext, Upload } from "./context";
import { type FileBlockKind, pickInto } from "./insert";
import { upload } from "./uploads";

/** What a block that holds a file is drawn with. */
export interface FilePartProps extends BlockPartProps {
  editor: Editor;
  context: FilesContext;
}

export const NOT_HERE = "This file is not on this page";

/** The upload of this block, if one runs or has failed. */
export function useUpload({ node, context }: FilePartProps): Upload | null {
  const uploads = useStore(context.uploads);
  return uploads.get(idOf(node) ?? "") ?? null;
}

/** Gives the keyboard back to the text, with the block chosen as it was when its controls were entered. */
export function backToText({ editor, getPos }: FilePartProps): void {
  const pos = getPos();
  const { state, view } = editor;
  if (pos !== undefined) view.dispatch(state.tr.setSelection(NodeSelection.create(state.doc, pos)));
  view.focus();
}

/** Escape in a control of the block leaves the block. */
export const leaveOnEscape = (props: FilePartProps) => (event: KeyboardEvent) => {
  if (event.key !== "Escape") return;
  event.stopPropagation();
  backToText(props);
};

function removeBlock({ editor, getPos, node }: FilePartProps): void {
  const pos = getPos();
  if (pos === undefined) return;
  const { state, view } = editor;
  view.dispatch(state.tr.delete(pos, pos + node.nodeSize));
  view.focus();
}

const percent = (sent: number, size: number): number =>
  size === 0 ? 100 : Math.min(100, Math.round((sent / size) * 100));

/** How far the file is, in a bar and in a number, with the way to stop it. */
export function Uploading({ upload: running }: { upload: Extract<Upload, { is: "uploading" }> }) {
  const done = percent(running.sent, running.file.size);
  return (
    <div className="blk-upload">
      <span className="blk-upload-name">{running.file.name}</span>
      <div
        role="progressbar"
        aria-label={`Uploading ${running.file.name}`}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={done}
        className="blk-progress"
      >
        <div className="blk-progress-bar" style={{ inlineSize: `${done}%` }} />
      </div>
      <span className="blk-upload-percent">{done}%</span>
      <Button size="sm" variant="ghost" onClick={running.stop}>
        Cancel
      </Button>
    </div>
  );
}

interface FailedProps {
  part: FilePartProps;
  upload: Extract<Upload, { is: "failed" }>;
}

/** What went wrong, in words, and the two things to do about it. */
export function Failed({ part, upload: failed }: FailedProps) {
  const id = idOf(part.node);
  return (
    <div className="blk-upload" role="group" aria-label={`${failed.file.name} was not uploaded`}>
      <span className="blk-upload-name">{failed.file.name}</span>
      <span role="alert" className="blk-upload-why">
        {failed.why}
      </span>
      <Button
        size="sm"
        iconStart={<Icon icon={RefreshCw} size="sm" />}
        onClick={() => {
          if (id !== null) upload(part.editor, part.context, id, failed.file);
        }}
      >
        Try again
      </Button>
      <Button
        size="sm"
        variant="ghost"
        iconStart={<Icon icon={X} size="sm" />}
        onClick={() => removeBlock(part)}
      >
        Remove
      </Button>
    </div>
  );
}

interface EmptyProps {
  part: FilePartProps;
  kind: FileBlockKind;
  icon: ReactNode;
  children: string;
}

/** A block that waits for its file: the whole of it is the button that chooses one. */
export function Empty({ part, kind, icon, children }: EmptyProps) {
  const id = idOf(part.node);
  return (
    <button
      type="button"
      className="blk-file-empty"
      onKeyDown={leaveOnEscape(part)}
      onClick={() => {
        if (id !== null) pickInto(part.editor, part.context, id, kind);
      }}
    >
      {icon}
      {children}
    </button>
  );
}

/** A file that this page does not have, or that this reader may not see: its text stands for it. */
export function Missing({ icon, text }: { icon: ReactNode; text: string }) {
  return (
    <div className="blk-file-missing">
      {icon}
      <span className="blk-file-name">{text}</span>
      <span className="blk-file-note">{NOT_HERE}</span>
    </div>
  );
}
