/**
 * Everything that is one step of the undo history: one name for each thing a person does to a page
 * that is not plain typing. Whoever adds a name has to add its row to the two tables that go through
 * all of them, `steps.test.tsx` and the browser's `blocks-caret.spec.ts`, or neither compiles.
 * This module imports nothing, so that the browser tests can read the list.
 */
export const STEPS = [
  // A block is made or becomes another one.
  "block",
  "markdown",
  "addBelow",
  "turnInto",
  "blockColour",
  // Blocks as a whole.
  "duplicate",
  "moveUp",
  "moveDown",
  "indent",
  "outdent",
  "delete",
  "dragBlocks",
  // What a block has beside its text.
  "tick",
  "language",
  "longLines",
  "view",
  "height",
  "table",
  "files",
  "removeFile",
  "width",
  "align",
  "description",
  "pageLink",
  "mention",
  "subpage",
  // Text.
  "mark",
  "markKey",
  "textColour",
  "link",
  "typedLink",
  // The clipboard and the mouse.
  "paste",
  "pasteLink",
  "cut",
  "dropText",
  // A suggestion of a language model, put on the page.
  "help",
] as const;

export type StepName = (typeof STEPS)[number];
