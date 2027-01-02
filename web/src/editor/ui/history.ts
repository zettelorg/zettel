import { type Editor, Extension } from "@tiptap/core";
import { Plugin, type Transaction } from "@tiptap/pm/state";
import { AddMarkStep, RemoveMarkStep } from "@tiptap/pm/transform";

import { focusText } from "../focusText";
import { causedByYjs } from "../schema/origin";
import { cutHistory, isInStep, type StepName } from "./steps";

/** What ProseMirror calls the things a clipboard and a mouse do, and the step each of them is. */
const EVENTS: Record<string, StepName> = { paste: "paste", cut: "cut", drop: "dropText" };

/**
 * The step that a change is which did not come through the door of `steps.ts`: the browser pastes,
 * cuts and drops by itself, Markdown is read while typing, and the keys for bold and the like belong
 * to the marks. `null` for plain typing, and for what others did.
 */
export function stepOf(tr: Transaction): StepName | null {
  if (!tr.docChanged || causedByYjs([tr])) return null;
  const event: unknown = tr.getMeta("uiEvent");
  const named = typeof event === "string" ? EVENTS[event] : undefined;
  if (named !== undefined) return named;
  if (tr.getMeta("inputRule") !== undefined) return "markdown";
  const isMarked = tr.steps.some(
    (step) => step instanceof AddMarkStep || step instanceof RemoveMarkStep,
  );
  return isMarked ? "markKey" : null;
}

/** On an element in the text that has an undo of its own, and keeps the keyboard: what is done there is no step of the page. */
export const OWN_KEYS = "data-own-keys";

const hasOwnKeys = (target: Element): boolean => target.closest(`[${OWN_KEYS}]`) !== null;

type Field = HTMLInputElement | HTMLTextAreaElement;

const fieldOf = (target: EventTarget | null): Field | null =>
  target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement ? target : null;

/** Undo or redo, if that is what the key asks for on this keyboard. */
function asked(event: KeyboardEvent): "undo" | "redo" | null {
  if (!(event.ctrlKey || event.metaKey) || event.altKey) return null;
  const key = event.key.toLowerCase();
  if (key === "z") return event.shiftKey ? "redo" : "undo";
  return key === "y" && !event.shiftKey ? "redo" : null;
}

/** What each field of a control said when the keyboard came to it. */
type Entered = WeakMap<Field, string>;

/**
 * The browser keeps a history of its own for everything that can be edited in the window, and would
 * undo typing in the page with it: as a deletion that goes to everybody and is itself a new step. It
 * never runs here. A field of a control keeps it for its own typing, and for nothing older.
 */
function stopOwnUndo(event: InputEvent, entered: Entered): void {
  if (event.inputType !== "historyUndo" && event.inputType !== "historyRedo") return;
  const field = fieldOf(event.target);
  const hasOwn = field !== null && field.value !== entered.get(field);
  if (!hasOwn || event.inputType === "historyRedo") event.preventDefault();
}

/** The keys for undo and redo, pressed on a control: they mean the page, as they do in its text. */
function passKeys(event: KeyboardEvent, editor: Editor): void {
  const wanted = asked(event);
  const { target } = event;
  if (wanted === null || !(target instanceof Element) || fieldOf(target) || hasOwnKeys(target))
    return;
  const { dom } = editor.view;
  const isInText = dom.contains(target) && target.closest("[data-block-control]") === null;
  if (isInText) return;
  event.preventDefault();
  event.stopPropagation();
  if (wanted === "undo") editor.commands.undo();
  else editor.commands.redo();
}

/** A button of a block that the mouse pressed gives the keyboard back to the text. */
function giveFocusBack(event: MouseEvent, editor: Editor): void {
  const { target } = event;
  const button = target instanceof Element ? target.closest("[data-block-control] button") : null;
  if (event.detail === 0 || !button || button.hasAttribute("aria-haspopup")) return;
  if (hasOwnKeys(button)) return;
  queueMicrotask(() => {
    if (document.activeElement === button && !editor.isDestroyed) focusText(editor);
  });
}

function guard(editor: Editor) {
  const { dom } = editor.view;
  // What is drawn over the text stands beside it, under the same parent.
  const around = dom.parentElement ?? dom;
  const entered: Entered = new WeakMap();
  const onFocus = (event: FocusEvent) => {
    const field = fieldOf(event.target);
    if (field) entered.set(field, field.value);
  };
  const onBeforeInput = (event: InputEvent) => stopOwnUndo(event, entered);
  const onKeyDown = (event: KeyboardEvent) => passKeys(event, editor);
  const onClick = (event: MouseEvent) => giveFocusBack(event, editor);
  around.addEventListener("focusin", onFocus, true);
  around.addEventListener("beforeinput", onBeforeInput, true);
  around.addEventListener("keydown", onKeyDown, true);
  dom.addEventListener("click", onClick);
  return {
    destroy: () => {
      around.removeEventListener("focusin", onFocus, true);
      around.removeEventListener("beforeinput", onBeforeInput, true);
      around.removeEventListener("keydown", onKeyDown, true);
      dom.removeEventListener("click", onClick);
    },
  };
}

/**
 * There is one undo in a page: the shared one. Everything that is not plain typing is a step of its
 * own in it, also what does not come through a menu or a button of ours, and the browser's own undo
 * never runs.
 */
export const OneHistory = Extension.create({
  name: "oneHistory",
  onBeforeCreate() {
    const { editor } = this;
    const cutAround = ({ transaction }: { transaction: Transaction }) => {
      if (!isInStep(editor) && stepOf(transaction) !== null) cutHistory(editor);
    };
    // Before the change is written, so that it begins an entry, and after it, so that it ends one.
    editor.on("beforeTransaction", cutAround);
    editor.on("transaction", cutAround);
  },
  addProseMirrorPlugins() {
    const { editor } = this;
    return [new Plugin({ view: () => guard(editor) })];
  },
});
