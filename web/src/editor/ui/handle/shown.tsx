import type { Editor } from "@tiptap/core";
import { useCallback } from "react";

import { floating, useFloating, type Where } from "../floating";
import type { LazyFormat } from "../format/lazy";
import { blockWithId } from "../steps";
import { useStore } from "../store";
import type { HandleState } from "./held";
import type { LazyHandle } from "./lazy";

interface ShownProps {
  editor: Editor;
  state: HandleState;
  lazy: LazyHandle;
  /** What draws the entries of the menu, which is fetched by itself. */
  menu: LazyFormat;
}

const LOADING = "Loading…";
export const NO_MENU = "The menu could not be loaded";

interface RoomProps {
  editor: Editor;
  id: string;
  hasFailed: boolean;
}

/**
 * What stands for the menu of a block that its key asked for before the handle it hangs from has
 * come: that it is loading, at the block, or that it could not be loaded. The keyboard stays in
 * the text, and whoever goes on there gives the menu up (`hover.ts`).
 */
function MenuRoom({ editor, id, hasFailed }: RoomProps) {
  const where = useCallback<Where>(() => {
    const block = blockWithId(editor, id);
    return block ? { from: block.pos + 1, to: block.pos + 1 } : null;
  }, [editor, id]);
  const place = useFloating(editor, where);
  return (
    <div
      ref={place}
      role="status"
      className={`${floating} rounded-md border border-line bg-surface px-2 py-1 text-xs text-ink-muted shadow-md`}
    >
      {hasFailed ? NO_MENU : LOADING}
    </div>
  );
}

/**
 * The handle beside a block, once what draws it has been fetched. Until then nothing stands
 * beside a block, so there is nothing to press, and a menu that its key asked for has its room.
 */
export function HandleShown({ editor, state, lazy, menu }: ShownProps) {
  const fetched = useStore(lazy.state);
  const held = useStore(state.held);
  if (fetched.is === "here") {
    const { Handle } = fetched.parts;
    return <Handle editor={editor} state={state} menu={menu} />;
  }
  if (!held?.menu) return null;
  return <MenuRoom editor={editor} id={held.id} hasFailed={fetched.is === "failed"} />;
}
