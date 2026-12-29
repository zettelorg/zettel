/**
 * What shows HTML and diagrams in the head of a block of code, and a line that is one link as a
 * preview or a player. It is fetched when a page first has such a block. Only `lazy.ts` asks for
 * this file. Whatever else imported it, or one of the files behind it, would put it back into the
 * file of the editor itself.
 */
// This file is fetched by the editor, so the editor is loaded before it. Naming the editor here
// says so to the bundler: without it, what this file and the editor both use is cut out of the
// editor's file into a third one, which is larger than a file may be.
import "../../editor";

export { ShownLink } from "./link/ShownLink";
export { Shown } from "./Shown";
