import type { Editor } from "@tiptap/core";
import { Fragment, type Node, Slice } from "@tiptap/pm/model";

import { parseId } from "@/api/boundary";
import type { FileId, PageId } from "@/api/types";

import { pageFilesOf } from "../files/context";
import { copyHere } from "../files/copies";
import { fileIdOf, holdsFile } from "../files/known";
import { idForCopy } from "../files/origins";
import type { PageRecord } from "../files/record";
import type { FileStore } from "../files/store";
import { canEdit } from "../steps";
import { parsePasted } from "./depth";

/** Which page each file in the pasted HTML was copied from. */
export type Sources = ReadonlyMap<FileId, PageId>;

const FROM_PAGE = "data-from-page";

/**
 * Says on every block with a file which page it is copied from: this one, or for a file that still
 * waits for its copy here, the page it came from.
 */
export function markSource(copied: ParentNode, page: PageId, record: PageRecord | null): void {
  for (const block of copied.querySelectorAll<HTMLElement>("[data-file-id]")) {
    const file = fileIdOf(block.dataset["fileId"]);
    const copy = file === null ? undefined : record?.copies.get().get(file);
    block.setAttribute(FROM_PAGE, copy?.from ?? page);
  }
}

/** Reads what `markSource` wrote, from HTML that is about to be pasted. */
export function readSources(html: string): Sources {
  const sources = new Map<FileId, PageId>();
  if (!html.includes(FROM_PAGE)) return sources;
  for (const block of parsePasted(html).querySelectorAll<HTMLElement>(
    `[data-file-id][${FROM_PAGE}]`,
  )) {
    const file = fileIdOf(block.dataset["fileId"]);
    const page = parseId("PageId", block.dataset["fromPage"]);
    if (file && page) sources.set(file, page);
  }
  return sources;
}

/** The files that the blocks of a slice name. */
export function filesIn(slice: Slice): FileId[] {
  const files = new Set<FileId>();
  slice.content.descendants((node) => {
    const file = fileIdOf(node.attrs["fileId"]);
    if (file) files.add(file);
  });
  return [...files];
}

/**
 * Sees to the files of blocks that are being pasted. The blocks go on the page at once, as they
 * are, like anything else that is pasted. A file of this page keeps its id, whatever is known of it,
 * and so does one that nothing names a page for. A file of another page is copied here, and the
 * blocks that name it get its id here when the server has answered: they are found in the document,
 * so whatever the person selects or types meanwhile is left alone.
 */
export function copyPasted(
  editor: Editor,
  files: FileStore | null,
  slice: Slice,
  sources: Sources,
): void {
  const page = canEdit(editor) ? pageFilesOf(editor, files) : null;
  if (!page || sources.size === 0) return;
  const wanted = new Map<FileId, PageId>();
  for (const file of filesIn(slice)) {
    const from = sources.get(file);
    if (from !== undefined) wanted.set(file, from);
  }
  copyHere(page, wanted);
}

/** For each block with a file in copied HTML, the id of the block it was copied from. */
export type CopiedFrom = readonly (string | null)[];

const HOLDS_FILE = 'div[data-type="image"], div[data-type="file"]';

/**
 * Reads from HTML that is about to be pasted which block each of its blocks with a file was copied
 * from, in their order. The clipboard keeps the id of a block, though a pasted block never takes it.
 */
export function readCopiedFrom(html: string): CopiedFrom {
  if (!html.includes("data-id")) return [];
  const blocks = parsePasted(html).querySelectorAll<HTMLElement>(HOLDS_FILE);
  return Array.from(blocks, (block) => block.dataset["id"] ?? null);
}

/**
 * Sees to pasted blocks that were copied or cut while their file was on its way: each waits for
 * the same file as the block it was copied from, shows how far it is, and gets it when it has
 * arrived. Such a block is given its id here, to be found again. Anything else is pasted as it is,
 * and so is everything when the blocks cannot be told apart by their order.
 */
export function followCopied(record: PageRecord, slice: Slice, copiedFrom: CopiedFrom): Slice {
  if (copiedFrom.length === 0) return slice;
  const blocks = slice.content.content;
  const holders = blocks.filter((node) => holdsFile(node.type.name));
  if (holders.length !== copiedFrom.length) return slice;
  const named = blocks.map((node): Node => {
    const from = copiedFrom[holders.indexOf(node)] ?? null;
    const id = from === null ? null : idForCopy(record, from);
    return id === null ? node : node.type.create({ ...node.attrs, id }, node.content, node.marks);
  });
  return new Slice(Fragment.fromArray(named), slice.openStart, slice.openEnd);
}
