import { useState } from "react";

import type { CellAt } from "./change";
import type { Editing } from "./editing";
import type { ValueWrites } from "./writes";

type Heard = Pick<Editing, "wish" | "onTyped" | "onSave" | "onWrong" | "onGone">;

/** What the editor of a cell says, and what becomes of it. `at` is the cell with what was there when it was opened. */
export function editingOf<Group>(writes: ValueWrites<Group>, at: CellAt): Heard {
  let now = at;
  return {
    onTyped: (text) => writes.typing(now, text),
    wish: () => writes.wish(now),
    onSave: (next, base = now.base) => {
      void writes.write({ ...now, base, next });
      // An editor for several things goes on from there.
      now = { ...now, base: next };
    },
    onWrong: (text, why) =>
      writes.hold({ ...now, next: { kind: "text", text } }, { is: "wrong", why }),
    onGone: () => writes.leave(now),
  };
}

/**
 * The one way from an editor to `ValueWrites`. What was in the cell when the editor was opened is what may be replaced: if
 * somebody else has written there meanwhile, both are told.
 */
export function useCellEditing<Group>(writes: ValueWrites<Group>, at: CellAt): Heard {
  const [heard] = useState(() => editingOf(writes, at));
  return heard;
}
