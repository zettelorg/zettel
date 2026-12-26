import type { Editor } from "@tiptap/core";
import { Fragment, type Node, Slice } from "@tiptap/pm/model";

import { parseId } from "@/api/boundary";
import type { FileId, PageId } from "@/api/types";

import type { FileStore } from "../files/store";
import { asOneStep } from "../steps";

/** Which page each file in the pasted HTML was copied from. */
export type Sources = ReadonlyMap<FileId, PageId>;

const FROM_PAGE = "data-from-page";

/** Says on every block with a file which page it is copied from. */
export function markSource(copied: ParentNode, page: PageId): void {
  for (const block of copied.querySelectorAll("[data-file-id]")) {
    block.setAttribute(FROM_PAGE, page);
  }
}

/** Reads what `markSource` wrote, from HTML that is about to be pasted. */
export function readSources(html: string): Sources {
  const sources = new Map<FileId, PageId>();
  if (!html.includes(FROM_PAGE)) return sources;
  const { body } = new DOMParser().parseFromString(html, "text/html");
  for (const block of body.querySelectorAll<HTMLElement>(`[data-file-id][${FROM_PAGE}]`)) {
    const file = parseId("FileId", block.dataset["fileId"]);
    const page = parseId("PageId", block.dataset["fromPage"]);
    if (file && page) sources.set(file, page);
  }
  return sources;
}

const fileOf = (node: Node): FileId | null => {
  const id: unknown = node.attrs["fileId"];
  return typeof id === "string" ? parseId("FileId", id) : null;
};

/** The files that the blocks of a slice name. */
export function filesIn(slice: Slice): FileId[] {
  const files = new Set<FileId>();
  slice.content.descendants((node) => {
    const file = fileOf(node);
    if (file) files.add(file);
  });
  return [...files];
}

/** What each pasted file is on this page: its id here, or `null` for one that cannot be here. */
type Swaps = ReadonlyMap<FileId, FileId | null>;

function swapIn(fragment: Fragment, swaps: Swaps): Fragment {
  const nodes = fragment.content.map((node) => {
    if (node.isText) return node;
    const file = fileOf(node);
    const isSwapped = file !== null && swaps.has(file);
    const attrs = isSwapped ? { ...node.attrs, fileId: swaps.get(file) ?? null } : node.attrs;
    return node.type.create(attrs, swapIn(node.content, swaps), node.marks);
  });
  return Fragment.fromArray(nodes);
}

const COPIES_AT_ONCE = 100;

/** Asks for the files of one other page, a hundred at a time. One that fails is not on this page. */
async function copyFrom(
  store: FileStore,
  page: PageId,
  files: readonly FileId[],
  swaps: Map<FileId, FileId | null>,
): Promise<void> {
  for (let at = 0; at < files.length; at += COPIES_AT_ONCE) {
    try {
      const copies = await store.copy(page, files.slice(at, at + COPIES_AT_ONCE));
      for (const { from, file } of copies) swaps.set(from, file.id);
    } catch {
      // The page is gone, or not this person's to read: its blocks keep their words and lose the file.
    }
  }
}

/**
 * What the files that are not on this page are here. Those of other pages are copied; one that no
 * page is named for, or that was deleted from this page, is no file here.
 */
async function swapsFor(
  store: FileStore,
  missing: readonly FileId[],
  sources: Sources,
): Promise<Swaps> {
  const swaps = new Map<FileId, FileId | null>(missing.map((file) => [file, null]));
  const byPage = new Map<PageId, FileId[]>();
  for (const file of missing) {
    const page = sources.get(file);
    if (page !== undefined && page !== store.page) {
      byPage.set(page, [...(byPage.get(page) ?? []), file]);
    }
  }
  await Promise.all([...byPage].map(([page, wanted]) => copyFrom(store, page, wanted, swaps)));
  return swaps;
}

/** The files this page is known to have. A paste that names only those needs no question. */
export class KnownFiles {
  private known: ReadonlySet<FileId> = new Set();

  /** Those of `files` that are not known to be here. */
  missing(files: readonly FileId[]): FileId[] {
    return files.filter((file) => !this.known.has(file));
  }

  add(files: Iterable<FileId>): void {
    this.known = new Set([...this.known, ...files]);
  }
}

/** The files of this page, asked for again: a file may have arrived since the last paste. */
async function listed(store: FileStore, known: KnownFiles): Promise<void> {
  try {
    known.add((await store.list()).map(({ id }) => id));
  } catch {
    // Without the list nothing more is known to be here: the words are pasted, those files are not.
  }
}

/**
 * Pastes blocks whose files are not known to be on this page: asks, copies those of other pages,
 * and only then inserts the blocks, with the ids the files have here. A file belongs to one page,
 * so a block that named a file of another page would show nothing.
 */
export async function pasteWithFiles(
  editor: Editor,
  store: FileStore,
  slice: Slice,
  sources: Sources,
  known: KnownFiles,
): Promise<void> {
  await listed(store, known);
  const swaps = await swapsFor(store, known.missing(filesIn(slice)), sources);
  if (editor.isDestroyed) return;
  known.add([...swaps.values()].filter((file) => file !== null));
  const swapped = new Slice(swapIn(slice.content, swaps), slice.openStart, slice.openEnd);
  asOneStep(editor, () => {
    const tr = editor.state.tr.replaceSelection(swapped).scrollIntoView();
    editor.view.dispatch(tr.setMeta("paste", true).setMeta("uiEvent", "paste"));
  });
}
