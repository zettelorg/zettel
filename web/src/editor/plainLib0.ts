/**
 * What the build puts in the place of two modules of `lib0` (`vite.config.ts`): `lib0/logging`, with
 * which Yjs says its few warnings in colour, and `lib0/dom`, which `y-tiptap` asks for the document.
 * Both brought a library for schemas into the editor's first file, which nothing asks for.
 *
 * The warnings are said all the same, in the console and without colours. `tooling/lib0.test.ts`
 * fails as soon as anything asks the two for more than this.
 */

export const doc: Document = document;

/** Stands for a colour or a weight among the words of a message, and is left out of it. */
const style = Symbol("style");

export const BOLD = style;
export const UNBOLD = style;
export const ORANGE = style;
export const RED = style;

const words = (message: readonly unknown[]): unknown[] => message.filter((part) => part !== style);

export const print = (...message: readonly unknown[]): void => console.log(...words(message));

export const warn = (...message: readonly unknown[]): void => console.warn(...words(message));
