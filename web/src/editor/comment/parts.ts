/**
 * The field that a comment is written in. It is a file of its own, fetched when somebody first
 * writes a comment: a page whose comments are only read never asks for it. Only the door of the
 * editor (`../index.ts`) asks for this file.
 */
// This file is fetched after the editor, whose modules it uses. Naming the editor here says so to
// the bundler: without it, what both use is cut out of the editor's file into a third one.
import "../editor";

export { CommentField } from "./CommentField";
