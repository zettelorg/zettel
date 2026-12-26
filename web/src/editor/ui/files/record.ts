import type { Editor } from "@tiptap/core";
import { ySyncPluginKey } from "@tiptap/y-tiptap";
import type * as Y from "yjs";

import type { FileId, PageId, StoredFile } from "@/api/types";

import { blockId, blocksOf, originalId } from "../../collab/blocks";
import { bodyOf } from "../../collab/body";
import { createStore, type Store } from "../store";
import { createKnown, fileIdOf, type KnownFiles } from "./known";

/** A file on its way to the page, or one that did not get there. Never part of the document. */
export type Upload =
  | {
      is: "uploading";
      file: File;
      /** The picture as the browser holds it, to show until the server has it. */
      preview: string | null;
      sent: number;
      stop: () => void;
    }
  | { is: "failed"; file: File; why: string };

/** A file of another page that is being put on this one as well, or could not be. */
export interface Copy {
  from: PageId;
  is: "copying" | "failed";
}

/**
 * What is known of the files of one document, and what is on its way to it. It belongs to the
 * document and not to an editor: a file that arrives after its editor was closed still gets into
 * its block, and an editor that is opened meanwhile shows how far it is.
 */
export interface PageRecord {
  /** By the id of the block each is for: a block that somebody moves is still found. */
  uploads: Store<ReadonlyMap<string, Upload>>;
  /** By the id each file has on the page it is copied from. */
  copies: Store<ReadonlyMap<FileId, Copy>>;
  known: KnownFiles;
  /** The file each block was sent, by block id, to give it to the block again. */
  placed: Map<string, StoredFile>;
  /** What each copied file is on this page, by its id on the other one. */
  copied: Map<FileId, StoredFile>;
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

const holdsFiles = (block: Y.XmlElement): boolean => ["image", "file"].includes(block.nodeName);

interface Owed {
  file: StoredFile;
  /** Whether the block takes the name the server stored, as after an upload. */
  named: boolean;
}

/** The file a block is to name according to the record, when it does not name it yet. */
function owedTo(record: PageRecord, block: Y.XmlElement): Owed | null {
  if (!holdsFiles(block)) return null;
  const now = fileIdOf(block.getAttribute("fileId"));
  const copy = now === null ? undefined : record.copied.get(now);
  if (copy) return { file: copy, named: false };
  const id = blockId(block);
  const sent = now === null && id !== null ? record.placed.get(originalId(id)) : undefined;
  return sent ? { file: sent, named: block.nodeName === "file" } : null;
}

/**
 * Gives every block the file that the record has for it: the one that was sent for it, or the copy
 * of the one it names from another page. Blocks are found in the document itself, by their id or by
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
    for (const { block, owed } of owing) {
      block.setAttribute("fileId", owed.file.id);
      if (owed.named) block.setAttribute("name", owed.file.name);
    }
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
    const uploads = [...record.uploads.get().values()];
    record.uploads.set(new Map());
    record.copies.set(new Map());
    for (const upload of uploads) {
      if (upload.is !== "uploading") continue;
      if (upload.preview !== null) URL.revokeObjectURL(upload.preview);
      upload.stop();
    }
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
    copies: createStore<ReadonlyMap<FileId, Copy>>(new Map()),
    known: createKnown(),
    placed: new Map(),
    copied: new Map(),
  };
  hold(doc, record);
  return record;
}

/**
 * A document was given up for another one of the same page, whose blocks have the same ids. What is
 * known of the files of the old one, and what is on its way to it, belongs to the new one from now
 * on: a file that arrives is given to its block there, an editor on the new document shows how far
 * it is, and the end of the old document ends nothing. A block that the new document lacks, because
 * it was never saved, gets nothing.
 */
export function passOn(from: Y.Doc, to: Y.Doc): void {
  const record = records.get(from);
  if (!record || records.has(to) || to.isDestroyed) return;
  hold(to, record);
  settle(to);
}
