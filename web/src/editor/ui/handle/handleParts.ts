/**
 * The handle beside a block and everything that only a pointer asks of it: the two buttons, the
 * menu that hangs from one of them, where the handle stands as the pointer moves, and blocks that
 * are dragged by it. It is fetched as soon as the editor stands, and answers no key, paste or drop
 * of files: those work without it, and so does moving blocks by keys. Only `lazy.ts` asks for this
 * file. Whatever else imported it, or one of the files behind it, would put it back into the file
 * of the editor itself.
 */
// This file is fetched by the editor, so the editor is loaded before it. Naming the editor here
// says so to the bundler: without it, what this file and the editor both use is cut out of the
// editor's file into a third one, which is larger than a file may be.
import "../../editor";

export { Handle } from "./Handle";
export { pointing } from "./pointing";
