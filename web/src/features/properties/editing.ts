import type { Person, Property, PropertyValue } from "@/api/types";

/** Where somebody goes on when they are done in a cell. `away`: they are elsewhere already, and the keyboard is there. */
export type Onward = "stay" | "down" | "next" | "before" | "away";

/** What the editor of a value needs, whatever its kind is, and what it says. */
export interface Editing {
  property: Property;
  /** What was there when it was opened. */
  value: PropertyValue | null;
  /** What is there at this moment, also when it has changed since, and when this editor is closed by now. */
  now: () => PropertyValue | null;
  /** Something is wanted here that takes a while to come. Tells later on whether the person has put nothing else here since. */
  wish: () => () => boolean;
  /** What it begins with in the place of that value: the letter that opened it. */
  start: string | null;
  /** What it is for, as it is read out: "Status of Order seeds". */
  label: string;
  /** People whom a guest has seen. */
  seen: readonly Person[];
  /** Whether a name that is not there can be made. Not where somebody only looks for something. */
  mayMake?: boolean;
  /** Something is typed and not stored: it is kept until it is. `null`: it was given up. */
  onTyped: (text: string | null) => void;
  /**
   * This is the value now. An editor for several things says so for each of them. `base` is what it was made of, if that is
   * neither what was there when the editor was opened nor what it has said last.
   */
  onSave: (next: PropertyValue | null, base?: PropertyValue | null) => void;
  /** What was typed is no such value, and the person has gone elsewhere. */
  onWrong: (typed: string, why: string) => void;
  /** It is no longer on the screen. If nobody has ended it, what was typed is kept. */
  onGone: () => void;
  onEnd: (onward: Onward) => void;
}
