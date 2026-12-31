import type { Person, Property, PropertyValue } from "@/api/types";

/** Where somebody goes on when they are done in a cell. */
export type Onward = "stay" | "down" | "next" | "before";

/** What the editor of a value needs, whatever its kind is, and what it says. */
export interface Editing {
  property: Property;
  /** What was there when it was opened. */
  value: PropertyValue | null;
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
  /** This is the value now. An editor for several things says so for each of them. */
  onSave: (next: PropertyValue | null) => void;
  /** What was typed is no such value, and the person has gone elsewhere. */
  onWrong: (typed: string, why: string) => void;
  /** It is no longer on the screen. If nobody has ended it, what was typed is kept. */
  onGone: () => void;
  onEnd: (onward: Onward) => void;
}
