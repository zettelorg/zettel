import type { FileId, PageId } from "@/api/types";

import type { PageFiles } from "./context";
import { nowKnown } from "./known";
import { type Copy, holderOf, type PageRecord, settle } from "./record";

/** As many as the server copies in one request. */
const COPIES_AT_ONCE = 100;

function mark(record: PageRecord, files: readonly FileId[], copy: Copy | null): void {
  const all = new Map(record.copies.get());
  for (const file of files) {
    if (copy) all.set(file, copy);
    else all.delete(file);
  }
  record.copies.set(all);
}

/**
 * Asks for some files of one other page, and writes down what each is here. The blocks that name
 * them are given the new ids in the document, whenever the answer comes and wherever they are by
 * then. A request that fails leaves them as they are, to be asked for again.
 */
async function copyFrom(page: PageFiles, from: PageId, files: readonly FileId[]): Promise<void> {
  const { store, record } = page;
  mark(record, files, { from, is: "copying" });
  try {
    const copies = await store.copy(from, files);
    // The document that the page has by now, which may be another one than when this began.
    const doc = holderOf(record);
    if (doc === null) return;
    for (const { from: there, file } of copies) record.copied.set(there, file);
    nowKnown(
      record.known,
      copies.map(({ file }) => file),
    );
    // One that the other page does not have is no file here either, and its block says so.
    mark(record, files, null);
    settle(doc);
  } catch {
    if (holderOf(record) !== null) mark(record, files, { from, is: "failed" });
  }
}

/** Whether nothing is left to ask about a file: it is here, has a copy here, or is being copied. */
function isSettled(record: PageRecord, file: FileId): boolean {
  const isHere = record.known.state.get().files.has(file) || record.copied.has(file);
  return isHere || record.copies.get().get(file)?.is === "copying";
}

/**
 * Puts files of other pages on this one as well: `wanted` says for each which page it is from. A
 * file belongs to one page, so a block that names a file of another page shows nothing until the
 * file has a copy here. Nothing waits for that: the blocks are on the page already.
 */
export function copyHere(page: PageFiles, wanted: ReadonlyMap<FileId, PageId>): void {
  const byPage = new Map<PageId, FileId[]>();
  for (const [file, from] of wanted) {
    if (from === page.store.page || isSettled(page.record, file)) continue;
    byPage.set(from, [...(byPage.get(from) ?? []), file]);
  }
  for (const [from, files] of byPage) {
    for (let at = 0; at < files.length; at += COPIES_AT_ONCE) {
      void copyFrom(page, from, files.slice(at, at + COPIES_AT_ONCE));
    }
  }
}
