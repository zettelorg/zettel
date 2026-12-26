import type { AnyExtension } from "@tiptap/core";

import { BaseKeys } from "../schema/baseKeys";
import type { CreateId } from "../schema/ids";
import { schemaExtensions } from "../schema/nodes";
import { NoAutomaticTableRepair } from "../schema/table";
import { UniqueIds } from "../schema/uniqueIds";
import { PasteIntoCells } from "./cells";
import { KeepOneBlock } from "./keepOneBlock";
import { BlockKeys } from "./keymap";
import { NativeCaret } from "./nativeCaret";
import { Outline } from "./outlinePlugin";

/** The schema with everything a page needs to be edited, by one person or by many. */
export const blockEditing = (createId: CreateId): AnyExtension[] => [
  ...schemaExtensions,
  NoAutomaticTableRepair,
  UniqueIds.configure({ createId }),
  NativeCaret,
  KeepOneBlock,
  Outline,
  PasteIntoCells,
  BlockKeys,
  BaseKeys,
];
