import { type Effect, type Event, initial, type Phase, type State } from "../machine";

/** Short hands for tests of the machine. */

export const names = (effects: readonly Effect[]) => effects.map((effect) => effect.do);
export const at = (phase: Phase, more: Partial<State> = {}): State => ({
  ...initial,
  phase,
  ...more,
});
export const live: Phase = { is: "live", writing: { is: "open" } };
export const close = (code: number, held = false): Event => ({ type: "closed", code, held });
export const some = { unsent: true };
export const none = { unsent: false };
