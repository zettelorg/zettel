import type { AnyExtension } from "@tiptap/core";

import "../editor.css";
import "./pages/pages.css";
import "./text/text.css";
import { assemble, type BlockUiOptions } from "./parts";

export type { BlockUiOptions } from "./parts";
export type { PageDirectory, PageEntry } from "./pages/directory";
export type { FileStore } from "./files/store";
/**
 * The uploads of a document: they go on when its page is left, so whoever keeps documents open has
 * to keep one that still has some, and to ask before the tab closes.
 */
export { uploadsOf, type Uploads } from "./files/uploads";
/** For whoever gives a document up for another one of the same page. */
export { passOn as passFilesOn } from "./files/record";

/** What a page draws around its blocks and offers for them: menus, handles, previews. */
export const blockUi = (options: BlockUiOptions = {}): AnyExtension[] => assemble(options);
