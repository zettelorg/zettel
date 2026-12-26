import type { Editor } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";

import { errorMessage } from "@/api/errors";
import type { StoredFile } from "@/api/types";

import { originalId } from "../../collab/blocks";
import { idOf, readBlocks } from "../../flat/model";
import { asOneStep } from "../steps";
import { type FilesContext, fileIdOf, nowKnown, setUpload, type Upload } from "./context";

/** The blocks that are the one with this id, or a copy of it that a merge left. */
const blocksOf = (doc: Node, id: string) =>
  readBlocks(doc).filter(({ node }) => {
    const own = idOf(node);
    return own !== null && originalId(own) === id;
  });

const holdsFiles = (node: Node): boolean => ["image", "file"].includes(node.type.name);

/**
 * Gives the block its file, by attributes alone. A block that is gone gets nothing, and nothing
 * else is changed for it; one that has a file already keeps it.
 */
export function place(editor: Editor, block: string, file: StoredFile): boolean {
  if (editor.isDestroyed) return false;
  const { tr } = editor.state;
  for (const { node, pos } of blocksOf(tr.doc, block)) {
    if (!holdsFiles(node) || fileIdOf(node.attrs["fileId"]) !== null) continue;
    tr.setNodeAttribute(pos, "fileId", file.id);
    if (node.type.name === "file") tr.setNodeAttribute(pos, "name", file.name);
  }
  if (!tr.docChanged) return false;
  asOneStep(editor, () => editor.view.dispatch(tr));
  return true;
}

const isStopped = (error: unknown): boolean =>
  error instanceof DOMException && error.name === "AbortError";

const previewOf = (file: File): string | null =>
  file.type.startsWith("image/") ? URL.createObjectURL(file) : null;

/**
 * Sends the file for the block with that id. The block shows how far it is; when the file has
 * arrived the block is looked up again, as it may have been moved, or deleted, meanwhile.
 */
export function upload(editor: Editor, context: FilesContext, block: string, file: File): void {
  const { files } = context;
  if (!files) return;
  const stopper = new AbortController();
  const preview = context.uploads.get().get(block)?.preview ?? previewOf(file);
  const running = (sent: number) =>
    setUpload(context, block, {
      is: "uploading",
      file,
      preview,
      sent,
      stop: () => stopper.abort(),
    });
  running(0);
  files.upload(file, { progress: running }, stopper.signal).then(
    (stored) => {
      nowKnown(context, stored);
      context.placed.set(block, stored);
      place(editor, block, stored);
      setUpload(context, block, null);
    },
    (error: unknown) => {
      const failed: Upload = { is: "failed", file, preview, why: errorMessage(error) };
      setUpload(context, block, isStopped(error) ? null : failed);
    },
  );
}

/**
 * Somebody who moves a block at the moment its file arrives moves a copy without the file. Whoever
 * sent the file knows which block it was for, and gives it to the copy.
 */
export function placeAgain(editor: Editor, context: FilesContext): void {
  for (const [block, file] of context.placed) place(editor, block, file);
}
