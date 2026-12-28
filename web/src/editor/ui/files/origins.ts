import type { BlockId } from "@/api/types";

import { createRandomId, originalId } from "../../schema/ids";
import type { PageRecord } from "./record";

/**
 * A file that is on its way belongs to the file a block waits for, not to the id of the block. A
 * block that is cut and pasted or duplicated meanwhile is a new block with a new id: it shows the
 * same progress, and gets the same file when it has arrived. The record keeps for each such copy the
 * block the file was first sent for, and whoever asks for the upload or the file of a block asks
 * through here.
 */

/** The block whose upload a block shares: the one the file was first sent for, or the block itself. */
export function originOf(record: PageRecord, block: BlockId): BlockId {
  // A copy that a merge has left of a block waits for what that block waits for.
  const own = originalId(block);
  return record.origins.get(own) ?? own;
}

/** Whether a file is on its way to a block, or has arrived for it. */
function isAwaited(record: PageRecord, block: BlockId): boolean {
  const origin = originOf(record, block);
  return record.uploads.get().has(origin) || record.placed.has(origin);
}

/**
 * The id for a copy of the block `from`, which then waits for the same file, or `null` when no file
 * is on its way to that block. The id is made here, to find the copy again when the file is there.
 */
export function idForCopy(record: PageRecord, from: BlockId): BlockId | null {
  if (!isAwaited(record, from)) return null;
  const id = createRandomId();
  record.origins.set(id, originOf(record, from));
  return id;
}

/** An upload was given up: the blocks that waited for it together are each their own again. */
export function release(record: PageRecord, origin: string): void {
  for (const [copy, from] of record.origins) {
    if (from === origin) record.origins.delete(copy);
  }
}
