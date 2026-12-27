import type { closeHistory as closeProseMirrorHistory } from "@tiptap/pm/history";

/**
 * What the build puts in the place of ProseMirror's history (`vite.config.ts`). The editor has no
 * such history: undo is the one that `y-tiptap` keeps for what this person wrote. `@tiptap/core`
 * imports `closeHistory` all the same, to end a step of that history after an input rule, and so
 * brought the whole of it into the editor's first file, with `rope-sequence`, for nothing.
 *
 * Without the history's plugin that call only sets a note on the transaction that nobody reads.
 * This does nothing instead. `tooling/history.test.ts` fails as soon as anything asks the history
 * for more than this.
 */
export const closeHistory: typeof closeProseMirrorHistory = (tr) => tr;
