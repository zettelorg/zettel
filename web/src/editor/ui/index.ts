import type { AnyExtension } from "@tiptap/core";

import "../editor.css";
import "./blocks/folds.css";
import "./contents/contents.css";
import "./pages/pages.css";
import "./text/text.css";
import { assemble, type BlockUiOptions } from "./parts";

export type { BlockUiOptions } from "./parts";
export type { PageDirectory, PageEntry } from "./pages/directory";
export type {
  AskedBy,
  CommentedText,
  Doing,
  MarkedWords,
  ShownThreads,
  TextComments,
  WordsLook,
} from "./comments/talk";
export type { HelpStanding, HelpText, Running, Suggestion, TextHelp, Wish } from "./help/talk";
export type { PeopleDirectory, PersonEntry } from "./people/directory";
export type { FileStore } from "./files/store";
export type { Uploads } from "./files/uploads";
export type { Asked, LinkShows, Offers, Try } from "./shown/link/links";
/**
 * The uploads of a document: they go on when its page is left, so whoever keeps documents open has
 * to keep one that still has some, and to ask before the tab closes. `passFilesOn` is for whoever
 * gives a document up for another one of the same page. Both may be asked at any time: what sends
 * files is fetched when a page first needs it, and nothing is on its way before.
 */
export { passOn as passFilesOn, uploadsOf } from "./files/lazy";

/** What a page draws around its blocks and offers for them: menus, handles, previews. */
export const blockUi = (options: BlockUiOptions = {}): AnyExtension[] => assemble(options);
