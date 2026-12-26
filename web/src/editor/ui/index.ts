import type { AnyExtension } from "@tiptap/core";

import "../editor.css";
import { assemble } from "./parts";

/** What a page draws around its blocks and offers for them: menus, handles, previews. */
export const blockUi = (): AnyExtension[] => assemble();
