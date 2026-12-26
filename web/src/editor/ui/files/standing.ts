import { useEffect } from "react";

import type { FileId, StoredFile } from "@/api/types";

import { useStore } from "../store";
import type { PageFiles } from "./context";
import { copyHere } from "./copies";
import { seek, type Standing, standingOf } from "./known";

export const UNCHECKED = "This file could not be checked";
export const UNCOPIED = "This file could not be copied";
export const COPYING = "Copying…";

/** What a block shows the file it names as: what the page knows of it, or how its copying goes. */
export type Shown = Standing | "copying" | "uncopied";

interface Stood {
  shown: Shown;
  /** Whether the question that `again` asks is on its way. */
  isAsking: boolean;
  /** What the server said of the file, once it has. */
  stored: StoredFile | undefined;
  /** Asks again what could not be asked: for the copy, or for the files of the page. */
  again: () => void;
}

/**
 * What is known of the file that a block names, kept up to date. `ask`: whether the page's files
 * are to be asked for because of this block. A file that is being copied from another page is
 * asked for when it has its id here.
 */
export function useStanding({ record, store, doc }: PageFiles, file: FileId, ask: boolean): Stood {
  const known = useStore(record.known.state);
  const copy = useStore(record.copies).get(file);
  const isCopied = copy !== undefined;
  useEffect(() => {
    if (ask && !isCopied) seek(record.known, store, file);
  }, [ask, isCopied, record, store, file, known]);
  if (copy) {
    return {
      shown: copy.is === "copying" ? "copying" : "uncopied",
      isAsking: copy.is === "copying",
      stored: undefined,
      again: () => copyHere({ record, store, doc }, new Map([[file, copy.from]])),
    };
  }
  return {
    shown: standingOf(record.known, known, file),
    isAsking: known.isAsking,
    stored: known.files.get(file),
    again: () => seek(record.known, store, file, true),
  };
}
