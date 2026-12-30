/**
 * What the build puts in the place of three modules of `lib0` (`vite.config.ts`): `lib0/logging`, with
 * which Yjs says its few warnings in colour, `lib0/dom`, which `y-tiptap` asks for the document, and
 * `lib0/environment`, which finds out where it runs. The first two brought a library for schemas into the
 * editor's first file, which nothing asks for, and the last one what reads a command line and an address.
 *
 * The warnings are said all the same, in the console and without colours. `tooling/lib0.test.ts`
 * fails as soon as anything asks the three for more than this.
 */

/** It is built for nothing else. */
export const isBrowser = true;

/** Yjs asks whether somebody is working on it. */
export const getVariable = (): null => null;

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
