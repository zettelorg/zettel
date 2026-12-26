import type { Command } from "@tiptap/pm/state";

import { deleteBlocks, moveDown } from "../flat/moving";
import { joinWithAbove, splitBlock } from "../flat/text";
import { turnInto } from "../flat/turnInto";
import { type Client, linesOf, run, select, stopCapturing, undoManagerOf } from "./client";
import { at, most, Page, type Texts } from "./modelPage";
import { outline, type Pair } from "./pair";
import type { Act, Edit, ModelStep, Person, Setting } from "./sequences";

function typeInMiddle({ editor }: Client, line: number, letter: string): boolean {
  const target = linesOf(editor.state.doc)[line];
  if (!target) return false;
  const pos = target.start + Math.floor(target.size / 2);
  editor.view.dispatch(editor.state.tr.insertText(letter, pos));
  return true;
}

function deleteLastWords(client: Client): boolean {
  const { editor } = client;
  const lines = linesOf(editor.state.doc);
  const line = lines.findLastIndex(({ size }) => size > 0);
  const size = lines[line]?.size;
  if (size === undefined) return false;
  select(client, line, 0, size);
  return editor.commands.deleteSelection();
}

const toggleCode: Command = (state, dispatch, view) =>
  turnInto({ kind: state.selection.$from.parent.type.spec.code ? "paragraph" : "code" })(
    state,
    dispatch,
    view,
  );

/** Does what somebody does, if it can be done. */
function perform(client: Client, act: Edit, setting: Setting, letter: string): void {
  const line = Math.min(setting.line, linesOf(client.editor.state.doc).length - 1);
  stopCapturing(client);
  if (line < 0) return;
  if (act === "type") {
    typeInMiddle(client, line, letter);
    return;
  }
  if (act === "delete" && setting.deletes === "last words") {
    deleteLastWords(client);
    return;
  }
  const size = linesOf(client.editor.state.doc)[line]?.size ?? 0;
  select(client, line, act === "split" ? Math.floor(size / 2) : 0);
  const commands: Record<Exclude<Edit, "type">, Command> = {
    delete: deleteBlocks,
    move: moveDown,
    turn: toggleCode,
    join: joinWithAbove(line),
    split: splitBlock,
  };
  run(client, commands[act]);
}

export interface Run {
  /** The step that did nothing, or after which something was wrong. */
  end: number;
  wrong: string[];
  hasDoubles: boolean;
  /** What both see after each step. */
  pages: string[];
}

/** Two people on one page, and next to it what a set of texts says that there has to be. */
class Model {
  readonly pages: Record<Person, Page>;
  private readonly pair: Pair;
  private readonly setting: Setting;
  private typed = 0;

  constructor(pair: Pair, setting: Setting) {
    this.pair = pair;
    this.setting = setting;
    this.pages = { ana: new Page(pair.a), bob: new Page(pair.b) };
  }

  /** What both see. */
  say(): string {
    return `${outline(this.pair.a)}  //  ${outline(this.pair.b)}`;
  }

  /** Returns what is wrong after it, and null if it did nothing. */
  take(step: ModelStep): string[] | null {
    return step === "sync" ? this.sync() : this.act(this.pages[step.person], step.act);
  }

  private act(page: Page, act: Act): string[] | null {
    const { undoStack, redoStack } = undoManagerOf(page.client);
    if (act === "undo" || act === "redo") {
      const stack = act === "undo" ? undoStack : redoStack;
      return stack.length === 0 ? null : page.revert(act);
    }
    const letter = String.fromCharCode("0".charCodeAt(0) + this.typed++);
    const before = undoStack.at(-1);
    const wrong = page.edit(act, () => perform(page.client, act, this.setting, letter));
    return undoStack.at(-1) === before ? null : wrong;
  }

  private sync(): string[] {
    const { ana, bob } = this.pages;
    const wanted = this.together();
    this.pair.sync();
    for (const { client } of [ana, bob]) client.guard.allStored();
    const differ = outline(ana.client) === outline(bob.client) ? [] : ["the pages differ"];
    return [...ana.meet(wanted), ...bob.meet(wanted), ...differ];
  }

  /** What there has to be when both have got everything. */
  private together(): Texts {
    const { ana, bob } = this.pages;
    const wanted: Texts = new Map();
    for (const letter of new Set([...ana.texts.keys(), ...bob.texts.keys()])) {
      const [one, other] = [ana.changeOf(letter), bob.changeOf(letter)];
      const before = at(ana.texts, letter) - one;
      const gone = Math.max(-one, 0) + Math.max(-other, 0);
      // Both can have brought back the same.
      const come = Math.max(one, other, 0);
      wanted.set(letter, Math.min(Math.max(before - gone, 0) + come, most(letter)));
    }
    return wanted;
  }
}

/** Goes on until something is wrong, or a step does nothing. */
export function runModel(pair: Pair, steps: readonly ModelStep[], setting: Setting): Run {
  const model = new Model(pair, setting);
  const result: Run = { end: steps.length, wrong: [], hasDoubles: false, pages: [model.say()] };
  for (const [index, step] of steps.entries()) {
    const wrong = model.take(step);
    result.pages.push(model.say());
    result.hasDoubles ||= step === "sync" && model.pages.ana.hasDoubles();
    if (wrong === null || wrong.length > 0) return { ...result, end: index, wrong: wrong ?? [] };
  }
  return result;
}
