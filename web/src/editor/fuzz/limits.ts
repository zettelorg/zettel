import { Extension } from "@tiptap/core";
import { Plugin } from "@tiptap/pm/state";
import type * as Y from "yjs";

/** Far above what any real edit needs, far below what fills the memory. */
const MAX_APPENDED = 50;
const MAX_YJS_TRANSACTIONS = 500;

export class LoopError extends Error {
  override name = "LoopError";
}

/**
 * Plugins that keep reacting to each other never return to the event loop, so no timer can stop
 * them. ProseMirror shows each plugin every appended transaction, which is where to count.
 */
export const LoopLimit = Extension.create({
  name: "loopLimit",
  addProseMirrorPlugins: () => {
    let rounds = 0;
    return [
      new Plugin({
        appendTransaction: ([first]) => {
          rounds = first?.getMeta("appendedTransaction") === undefined ? 0 : rounds + 1;
          if (rounds > MAX_APPENDED) throw new LoopError("plugins keep appending transactions");
          return null;
        },
      }),
    ];
  },
});

/** Bounds the work one step may cause, in time and in Yjs transactions. */
export class Budget {
  private readonly deadline: number;
  private transactions = 0;

  constructor(milliseconds: number) {
    this.deadline = performance.now() + milliseconds;
  }

  watch(doc: Y.Doc): void {
    doc.on("beforeTransaction", () => {
      if (++this.transactions > MAX_YJS_TRANSACTIONS) {
        throw new LoopError("one step keeps causing Yjs transactions");
      }
    });
  }

  nextStep(): void {
    this.transactions = 0;
    if (performance.now() > this.deadline) throw new LoopError("the trace ran out of time");
  }
}
