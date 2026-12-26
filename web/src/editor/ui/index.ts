import type { AnyExtension } from "@tiptap/core";

import "../editor.css";
import { CaretBlockMark } from "./blocks/caretBlock";
import { BlockViews } from "./blocks/views";
import { Layer, type LayerPart } from "./layer";

const parts: readonly LayerPart[] = [];

/** What a page draws around its blocks and offers for them: menus, handles, previews. */
export const blockUi = (): AnyExtension[] => [
  BlockViews,
  CaretBlockMark,
  Layer.configure({ parts }),
];
