import type * as Lists from "@tiptap/pm/schema-list";

/**
 * What the build puts in the place of ProseMirror's commands for lists (`vite.config.ts`). They are for lists that are
 * nodes with items in them. Here a list is blocks one after the other, each with a level (`flat/`), and no node is
 * a list. `@tiptap/core` has three commands of its own that call them, which nobody calls, and so brought all of
 * them into the editor's first file.
 *
 * A command that says `false` does not apply. `tooling/lists.test.ts` fails as soon as anything asks for more.
 */
const never = () => false;

export const liftListItem: typeof Lists.liftListItem = () => never;
export const sinkListItem: typeof Lists.sinkListItem = () => never;
export const wrapInList: typeof Lists.wrapInList = () => never;
