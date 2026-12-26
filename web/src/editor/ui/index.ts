import type { AnyExtension } from "@tiptap/core";

import "../editor.css";
import "./pages/pages.css";
import "./text/text.css";
import { assemble, type BlockUiOptions } from "./parts";

export type { BlockUiOptions } from "./parts";
export type { PageDirectory, PageEntry } from "./pages/directory";
export type { FileStore } from "./files/store";

/** What a page draws around its blocks and offers for them: menus, handles, previews. */
export const blockUi = (options: BlockUiOptions = {}): AnyExtension[] => assemble(options);
