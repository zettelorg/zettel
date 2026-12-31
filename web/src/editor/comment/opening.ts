import { isFocusFree } from "@/lib/focus-free";

/**
 * Why a field for a comment is there. `asked`: a person has opened it, and writes in it next. `returned`: what
 * they sent from it was not taken, and is in it again. That is an answer, which comes when it comes: by
 * then they can be writing somewhere else.
 */
export type Opening = "asked" | "returned";

/** Whether the field takes the keyboard when it appears. An answer never takes it from anything. */
export function takesFocus(opening: Opening): boolean {
  switch (opening) {
    case "asked":
      return true;
    case "returned":
      return isFocusFree();
  }
}
