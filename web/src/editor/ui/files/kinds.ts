import { parseId } from "@/api/boundary";
import type { FileId } from "@/api/types";

/** The blocks that hold a file. */
export type FileBlockKind = "image" | "file";

/** Whether blocks of that name hold a file. */
export const holdsFile = (name: string): boolean => name === "image" || name === "file";

/** The id in a block's attribute, if it is one. A document may hold anything there. */
export const fileIdOf = (stored: unknown): FileId | null =>
  typeof stored === "string" ? parseId("FileId", stored) : null;
