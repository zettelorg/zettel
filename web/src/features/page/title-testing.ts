import { titleStep } from "./title-draft";
import {
  shownTitle,
  untouched,
  type Save,
  type Step,
  type TitleEvent,
  type TitleState,
  type Unsaved,
} from "./title-state";

/** Runs events one after the other, and keeps what came of them. */
export function run(events: readonly TitleEvent[], from: TitleState = untouched("Plan")) {
  const sent: Save[] = [];
  const replaced: string[] = [];
  const unsaved: Unsaved[] = [];
  let state = from;
  for (const event of events) {
    const step: Step = titleStep(state, event);
    state = step.state;
    if (step.save !== null) sent.push(step.save);
    if (step.replaced !== null) replaced.push(step.replaced);
    if (step.unsaved !== null) unsaved.push(step.unsaved);
  }
  return { state, sent, replaced, unsaved, shown: shownTitle(state) };
}

export const typed = (text: string, now = 0): TitleEvent => ({ type: "typed", text, now });
export const tick = (now: number): TitleEvent => ({ type: "tick", now });
export const flush = (): TitleEvent => ({ type: "flush" });
export const hide = (): TitleEvent => ({ type: "hide" });
export const leave = (): TitleEvent => ({ type: "leave" });
export const server = (title: string): TitleEvent => ({ type: "server", title });
export const saved = (id: number, title: string): TitleEvent => ({ type: "saved", id, title });
export const failed = (id: number, lost = false): TitleEvent => ({
  type: "failed",
  id,
  lost,
  why: lost ? "" : "This page is in the trash.",
});
export const taken = (id: number, theirs: string): TitleEvent => ({ type: "taken", id, theirs });
export const composing = (on: boolean, now = 0): TitleEvent => ({ type: "composing", on, now });
export const titles = (saves: readonly Save[]) => saves.map(({ title }) => title);
export const expected = (saves: readonly Save[]) => saves.map((save) => save.expected);

/** "Plan B" was typed over "Plan", and is on its way as the first save. */
export const saving = run([typed("Plan B"), flush()]).state;
