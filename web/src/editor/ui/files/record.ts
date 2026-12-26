import type { Editor } from "@tiptap/core";
import { ySyncPluginKey } from "@tiptap/y-tiptap";
import type * as Y from "yjs";

import type { FileId, PageId, StoredFile } from "@/api/types";

import { blockId, blocksOf } from "../../collab/blocks";
import { bodyOf } from "../../collab/body";
import { setAttributes } from "../../collab/inlinePieces";
import { createStore, type Store } from "../store";
import { createKnown, fileIdOf, holdsFile, type KnownFiles } from "./known";
import { originOf } from "./origins";

/** A file on its way to the page, or one that did not get there. Never part of the document. */
export type Upload =
  | {
      is: "uploading";
      file: File;
      /** The picture as the browser holds it, to show until the server has it. */
      preview: string | null;
      sent: number;
      /** Whether it failed in a way that may pass, and waits to be sent again by itself. */
      isWaiting: boolean;
      stop: () => void;
    }
  | { is: "failed"; file: File; why: string };

/** A file of another page that is being put on this one as well, or could not be. */
export interface Copy {
  from: PageId;
  is: "copying" | "failed";
}

/** How large a picture is, in its own pixels. */
export interface Shape {
  width: number;
  height: number;
}

/**
 * What is known of the files of one document, and what is on its way to it. It belongs to the
 * document and not to an editor: a file that arrives after its editor was closed still gets into
 * its block, and an editor that is opened meanwhile shows how far it is.
 */
export interface PageRecord {
  /**
   * By the id of the block each was first sent for: a block that somebody moves is still found, and
   * its copies find it through `origins`.
   */
  uploads: Store<ReadonlyMap<string, Upload>>;
  /** For each copy of a block that waits for a file, the block the file was first sent for. */
  origins: Map<string, string>;
  /** By the id each file has on the page it is copied from. */
  copies: Store<ReadonlyMap<FileId, Copy>>;
  known: KnownFiles;
  /** The file each block was sent, by the id of the block it was first sent for, to give it again. */
  placed: Map<string, StoredFile>;
  /** What each copied file is on this page, by its id on the other one. */
  copied: Map<FileId, StoredFile>;
  /**
   * How large each picture was when it was last seen, by the id of its file, or by the address of
   * its preview while it is on its way: the room for it is kept before it has loaded again.
   */
  shapes: Map<string, Shape>;
}

/**
 * Marks what is written when a file has arrived. It is a change like any other, to be sent to the
 * others, but no step of undo: undoing it would leave a block that names nothing, for a file that
 * is there.
 */
export const filesOrigin = { name: "files" };

const records = new WeakMap<Y.Doc, PageRecord>();

/** The document an editor shows, or `null` for one that is shared with nobody. */
export const docOf = (editor: Editor): Y.Doc | null =>
  ySyncPluginKey.getState(editor.state)?.doc ?? null;

interface Owed {
  file: StoredFile;
  /** Whether the block takes the name the server stored, as after an upload. */
  named: boolean;
}

/**
 * What a block is told of a file that has arrived for it: which one it is, and for a picture how
 * large it is, if anybody has seen it, so that whoever opens the page keeps its place before it has
 * loaded.
 */
function give(record: PageRecord, block: Y.XmlElement, { file, named }: Owed): void {
  block.setAttribute("fileId", file.id);
  if (named) block.setAttribute("name", file.name);
  const shape = block.nodeName === "image" ? record.shapes.get(file.id) : undefined;
  if (!shape) return;
  // Numbers, as the document stores them.
  setAttributes(block, { naturalWidth: shape.width, naturalHeight: shape.height });
}

/** The file a block is to name according to the record, when it does not name it yet. */
function owedTo(record: PageRecord, block: Y.XmlElement): Owed | null {
  if (!holdsFile(block.nodeName)) return null;
  const now = fileIdOf(block.getAttribute("fileId"));
  const copy = now === null ? undefined : record.copied.get(now);
  if (copy) return { file: copy, named: false };
  const id = blockId(block);
  const sent = now === null && id !== null ? record.placed.get(originOf(record, id)) : undefined;
  return sent ? { file: sent, named: block.nodeName === "file" } : null;
}

/**
 * Gives every block the file that the record has for it: the one that was sent for it or for the
 * block it is a copy of, or the copy of the one it names from another page. Blocks are found in the document itself, by their id or by
 * the file they name, so nothing here depends on an editor, a position or a selection, and a block
 * that is gone gets nothing. The change is no step of undo.
 */
export function settle(doc: Y.Doc): void {
  const record = records.get(doc);
  if (!record || doc.isDestroyed) return;
  const owing = blocksOf(bodyOf(doc)).flatMap((block) => {
    const owed = owedTo(record, block);
    return owed ? [{ block, owed }] : [];
  });
  if (owing.length === 0) return;
  doc.transact(() => {
    for (const { block, owed } of owing) give(record, block, owed);
  }, filesOrigin);
}

/** Yjs types the keys more narrowly than what they are looked up with. */
const changedTypes = (transaction: Y.Transaction): ReadonlyMap<unknown, unknown> =>
  transaction.changed;

/**
 * Whenever blocks come or go by anything but the record itself, the record is read again. Somebody
 * who moves a block at the moment its file arrives moves a copy without the file, and a redo brings
 * a block back as it was first made. It is done after the change and all that belongs to it, as a
 * change of its own.
 */
function settleAgain(doc: Y.Doc, record: PageRecord): void {
  const body = bodyOf(doc);
  let isWaiting = false;
  doc.on("afterTransaction", (transaction: Y.Transaction) => {
    if (isWaiting || transaction.origin === filesOrigin) return;
    if (record.placed.size + record.copied.size === 0) return;
    if (!changedTypes(transaction).has(body)) return;
    isWaiting = true;
    queueMicrotask(() => {
      isWaiting = false;
      settle(doc);
    });
  });
}

/** The document that each record writes into now: the one it was made for, or the one that took its place. */
const holders = new WeakMap<PageRecord, Y.Doc>();

/** Ends what is on its way when the document goes: no answer could be written anywhere. */
function endWith(doc: Y.Doc, record: PageRecord): void {
  doc.on("destroy", () => {
    // Another document has taken this one's place, and what is on its way is for that one.
    if (holders.get(record) !== doc) return;
    // Stopping one gives its picture back to the browser and takes it from the record.
    for (const upload of [...record.uploads.get().values()]) {
      if (upload.is === "uploading") upload.stop();
    }
    record.uploads.set(new Map());
    record.copies.set(new Map());
  });
}

/**
 * The document that a record writes into now, or `null` when that is gone. An upload asks this when
 * its file has arrived, and not the document it was started for, which may have been given up.
 */
export function holderOf(record: PageRecord): Y.Doc | null {
  const doc = holders.get(record);
  return doc === undefined || doc.isDestroyed ? null : doc;
}

/** Makes `record` the one of `doc`, with all that follows from a change to either. */
function hold(doc: Y.Doc, record: PageRecord): void {
  records.set(doc, record);
  holders.set(record, doc);
  settleAgain(doc, record);
  endWith(doc, record);
}

/** The record of a document, made when it is first asked for. */
export function recordOf(doc: Y.Doc): PageRecord {
  const made = records.get(doc);
  if (made) return made;
  const record: PageRecord = {
    uploads: createStore<ReadonlyMap<string, Upload>>(new Map()),
    origins: new Map(),
    copies: createStore<ReadonlyMap<FileId, Copy>>(new Map()),
    known: createKnown(),
    placed: new Map(),
    copied: new Map(),
    shapes: new Map(),
  };
  hold(doc, record);
  return record;
}

/**
 * A document was given up for another one of the same page, whose blocks have the same ids. What is
 * known of the files of the old one, and what is on its way to it, belongs to the new one from now
 * on: a file that arrives is given to its block there, and to every copy of that block, an editor on
 * the new document shows how far it is, and the end of the old document ends nothing. A block that
 * the new document lacks, because it was never saved, gets nothing.
 */
export function passOn(from: Y.Doc, to: Y.Doc): void {
  const record = records.get(from);
  if (!record || records.has(to) || to.isDestroyed) return;
  hold(to, record);
  settle(to);
}
