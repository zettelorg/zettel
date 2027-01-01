import type { Editor } from "@tiptap/core";
import type { EditorState } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";

import { guardOf } from "../../collab/guardOf";
import type { Drawing } from "../drawnLater";
import type { Range } from "../kept";
import { createStore, type Store } from "../store";
import { type About, placeNow } from "./followed";

const abouts = new WeakMap<Editor, Store<About | null>>();

/** What the open card of an editor is about. The words of it stand out for as long. */
export function aboutIn(editor: Editor): Store<About | null> {
  const known = abouts.get(editor);
  if (known !== undefined) return known;
  const made = createStore<About | null>(null);
  abouts.set(editor, made);
  return made;
}

/** The marked words are not selected while somebody is in the card: they stand out in this way. */
export function helpDrawing(editor: Editor): Drawing {
  const store = aboutIn(editor);
  const now = (state: EditorState): Range | null => {
    const about = store.get();
    return about?.is === "marked" ? placeNow(state, about) : null;
  };
  return {
    draw: (state) => {
      const range = now(state);
      return range === null
        ? DecorationSet.empty
        : DecorationSet.create(state.doc, [
            Decoration.inline(range.from, range.to, { class: "commented-now" }),
          ]);
    },
    // Where words went that a change has written again, the page knows a moment later.
    isRight: (state, drawn) => {
      const [range, [is]] = [now(state), drawn.find()];
      return is?.from === range?.from && is?.to === range?.to;
    },
    begin: (again, check) => {
      const ends = [
        store.subscribe(again),
        guardOf(editor.state)?.onSettled(check) ?? (() => undefined),
      ];
      return () => ends.forEach((end) => end());
    },
  };
}
