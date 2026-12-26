import type { Editor } from "@tiptap/core";
import { NodeSelection } from "@tiptap/pm/state";
import { RefreshCw, X } from "lucide-react";
import type { KeyboardEvent, ReactNode } from "react";

import { Button, Icon } from "@/ui";

import { idOf } from "../../flat/model";
import type { BlockPartProps } from "../blocks/portals";
import { createStore, useStore } from "../store";
import { changeBlock } from "../steps";
import { useCanEdit } from "../useCanEdit";
import { type FilesContext, type PageFiles, pageFilesOf } from "./context";
import { type FileBlockKind, pickInto } from "./insert";
import { plainName } from "./names";
import { originOf } from "./origins";
import type { Upload } from "./record";
import { upload } from "./uploads";

/** What a block that holds a file is drawn with. */
export interface FilePartProps extends BlockPartProps {
  editor: Editor;
  context: FilesContext;
}

export const NOT_HERE = "This file is not on this page";

/** What in such a block is worked by itself: a button, a field, a link, the handle for the width. */
export const CONTROLS = 'button, input, a, [role="slider"]';

/** The files of the page this block is on, or `null` for a page that has none. */
export const pageOf = ({ editor, context }: FilePartProps): PageFiles | null =>
  pageFilesOf(editor, context.files);

const NO_UPLOADS = createStore<ReadonlyMap<string, Upload>>(new Map());

/** The upload of this block or of the block it is a copy of, if one runs or has failed. */
export function useUpload(part: FilePartProps): Upload | null {
  const record = pageOf(part)?.record;
  const uploads = useStore(record?.uploads ?? NO_UPLOADS);
  const id = idOf(part.node);
  return (record && id !== null ? uploads.get(originOf(record, id)) : null) ?? null;
}

/** Gives the keyboard back to the text, with the block chosen as it was when its controls were entered. */
export function backToText({ editor, getPos }: Pick<FilePartProps, "editor" | "getPos">): void {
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

/** Takes the block away, wherever it is by now, as a step of its own. */
function removeBlock({ editor, node }: FilePartProps): void {
  const removed = changeBlock(
    editor,
    "removeFile",
    idOf(node),
    ({ pos, end }) =>
      (state, dispatch) => {
        dispatch?.(state.tr.delete(pos, end));
        return true;
      },
  );
  if (removed) editor.view.focus();
}

const percent = (sent: number, size: number): number =>
  size === 0 ? 100 : Math.min(100, Math.round((sent / size) * 100));

interface NameProps {
  className: string;
  children: string;
}

/**
 * A name that somebody else chose, among words of ours: its direction is its own, and it has no
 * characters that turn the words after it around.
 */
export function Name({ className, children }: NameProps) {
  return <bdi className={className}>{plainName(children)}</bdi>;
}

export const AGAIN_SOON = "Trying again soon";

interface UploadingProps {
  part: FilePartProps;
  upload: Extract<Upload, { is: "uploading" }>;
}

/**
 * How far the file is, in a bar and in a number, with the way to stop it. One that did not get
 * through and is sent again by itself says so in place of the number.
 */
export function Uploading({ part, upload: running }: UploadingProps) {
  const done = percent(running.sent, running.file.size);
  return (
    <div className="blk-upload">
      <Name className="blk-upload-name">{running.file.name}</Name>
      <div
        role="progressbar"
        aria-label={`Uploading ${plainName(running.file.name)}`}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={done}
        className="blk-progress"
      >
        <div className="blk-progress-bar" style={{ inlineSize: `${done}%` }} />
      </div>
      <span className="blk-upload-percent">{running.isWaiting ? AGAIN_SOON : `${done}%`}</span>
      <Button size="sm" variant="ghost" onKeyDown={leaveOnEscape(part)} onClick={running.stop}>
        Cancel
      </Button>
    </div>
  );
}

interface FailedProps {
  part: FilePartProps;
  upload: Extract<Upload, { is: "failed" }>;
}

/** What went wrong, in words, and the two things to do about it, for those who may change the page. */
export function Failed({ part, upload: failed }: FailedProps) {
  const id = idOf(part.node);
  const page = pageOf(part);
  const mayEdit = useCanEdit(part.editor);
  const name = plainName(failed.file.name);
  return (
    <div className="blk-upload" role="group" aria-label={`${name} was not uploaded`}>
      <Name className="blk-upload-name">{failed.file.name}</Name>
      <span role="alert" className="blk-upload-why">
        {failed.why}
      </span>
      <Button
        size="sm"
        disabled={!mayEdit}
        iconStart={<Icon icon={RefreshCw} size="sm" />}
        onKeyDown={leaveOnEscape(part)}
        onClick={() => {
          if (id !== null && page) upload(page.doc, page.store, id, failed.file);
        }}
      >
        Try again
      </Button>
      <Button
        size="sm"
        variant="ghost"
        disabled={!mayEdit}
        iconStart={<Icon icon={X} size="sm" />}
        onKeyDown={leaveOnEscape(part)}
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

/**
 * A block that waits for its file: the whole of it is the button that chooses one. Somebody who may
 * only read the page is told that nothing is there, and offered nothing.
 */
export function Empty({ part, kind, icon, children }: EmptyProps) {
  const id = idOf(part.node);
  const mayEdit = useCanEdit(part.editor);
  if (!mayEdit) {
    return (
      <div className="blk-file-missing">
        {icon}
        <span className="blk-file-note">{kind === "image" ? "No image yet" : "No file yet"}</span>
      </div>
    );
  }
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

interface StandInProps {
  icon: ReactNode;
  text: string;
  /** What is the matter with the file. */
  note?: string;
  children?: ReactNode;
}

/**
 * What stands for a file that cannot be shown: its text, and why. By itself, a file that this page
 * does not have, or that this reader may not see.
 */
export function Missing({ icon, text, note = NOT_HERE, children }: StandInProps) {
  return (
    <div className="blk-file-missing">
      {icon}
      <Name className="blk-file-name">{text}</Name>
      <span className="blk-file-note">{note}</span>
      {children}
    </div>
  );
}

interface UnsureProps extends StandInProps {
  note: string;
  part: FilePartProps;
  /** `null` where trying again would change a page that may only be read. */
  again: (() => void) | null;
  /** Whether it is being tried at this moment. */
  isAsking?: boolean;
}

/**
 * A file of which nothing could be learned: the block keeps naming it, says so, and offers to ask
 * again. Being unable to ask is not the answer "no".
 */
export function Unsure({ part, again, isAsking = false, ...standIn }: UnsureProps) {
  return (
    <Missing {...standIn}>
      <Button
        size="sm"
        className="blk-file-again"
        disabled={again === null}
        loading={isAsking}
        iconStart={<Icon icon={RefreshCw} size="sm" />}
        onKeyDown={leaveOnEscape(part)}
        onClick={() => again?.()}
      >
        Try again
      </Button>
    </Missing>
  );
}

/** A file that is being asked for: its text, and what is going on, said to a screen reader as well. */
export function Waiting({ icon, text, note }: StandInProps & { note: string }) {
  return (
    <div className="blk-file-missing" role="status">
      {icon}
      <Name className="blk-file-name">{text}</Name>
      <span className="blk-file-note">{note}</span>
    </div>
  );
}
