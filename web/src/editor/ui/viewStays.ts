import { Extension } from "@tiptap/core";
import { Plugin, PluginKey, type StateField, type Transaction } from "@tiptap/pm/state";

import { PlaceKeeper } from "@/lib/keep-place";

import { isByOthers } from "../schema/origin";

/**
 * Whether it asks for the caret to be shown. What somebody else writes does so too, by the binding to Yjs, while the caret is
 * in sight. Nobody here has asked for that.
 */
const asks = (tr: Transaction): boolean => tr.scrolledIntoView && !isByOthers(tr);
/** How often that was asked for. */
const asked: StateField<number> = {
  init: () => 0,
  apply: (tr, count) => (asks(tr) ? count + 1 : count),
};
/** The same without a press: that asks as well, and is always where the view is already. */
const ledAway: StateField<number> = {
  init: () => 0,
  apply: (tr, count) => (asks(tr) && tr.getMeta("pointer") !== true ? count + 1 : count),
};
const key = new PluginKey<number>("viewStays");
const placeKey = new PluginKey<number>("placeStays");

/**
 * Whoever gives the text the focus and says that nothing may move is believed (`lib/focus.ts`, and the menus and dialogs as
 * they close). Safari goes to the caret all the same, if it was in the text before: within the call, so it is put back there
 * before anybody has seen it.
 */
function focusStays(dom: HTMLElement): void {
  const focus = dom.focus.bind(dom);
  dom.focus = (options) => {
    const around: [Element, number][] = [];
    for (let at: Element | null = dom; at; at = at.parentElement) around.push([at, at.scrollTop]);
    focus(options);
    if (options?.preventScroll !== true) return;
    for (const [at, top] of around) if (at.scrollTop !== top) at.scrollTop = top;
  };
}

/**
 * **The view moves only for a change that asks for it** (`tr.scrollIntoView()`), which is one that somebody types,
 * or a key that leads somewhere.
 *
 * ProseMirror moves it for one thing more. A text that gets the focus from a press on something that is no text, as a
 * picture is, has the browser put its caret at the start of the text. ProseMirror puts that back where the caret was
 * before, and then scrolls to it: nobody has pressed there. On a page that was only read until then the caret
 * is at the top.
 */
export const ViewStays = Extension.create({
  name: "viewStays",
  // Before whoever else has a say in this.
  priority: 2000,
  addProseMirrorPlugins() {
    let isAsked = false;
    return [
      new Plugin<number>({
        key,
        state: asked,
        view: ({ dom }) => {
          focusStays(dom);
          return {
            // Right before the view is moved, in the same turn.
            update: ({ state }, before) => {
              if (key.getState(state) === key.getState(before)) return;
              isAsked = true;
              queueMicrotask(() => {
                isAsked = false;
              });
            },
          };
        },
        props: { handleScrollToSelection: () => !isAsked },
      }),
    ];
  },
});

/**
 * What is read stays where it is when something above it changes its size, or a panel opens beside the text. For the text of
 * a page, beside `ViewStays`.
 */
export const PlaceStays = Extension.create({
  name: "placeStays",
  addProseMirrorPlugins: () => [
    new Plugin<number>({
      key: placeKey,
      state: ledAway,
      view: ({ dom }) => {
        const place = new PlaceKeeper(dom);
        return {
          update: ({ state }, before) => {
            if (placeKey.getState(state) !== placeKey.getState(before)) place.isLed();
          },
          destroy: () => place.stop(),
        };
      },
    }),
  ],
});
