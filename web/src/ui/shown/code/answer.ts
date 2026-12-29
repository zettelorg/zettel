import type { Answer, Wanted } from "./protocol";
import { tokenize } from "./tokenizer";

/**
 * What the worker makes of code. Some code keeps a grammar busy for seconds, which is why a page
 * that only shows code never reads it in its own thread (`colours.ts`).
 */
export function answer({ grammar, code }: Wanted): Answer {
  try {
    return tokenize(grammar, code);
  } catch {
    // Code that a grammar cannot read is shown as it was typed.
    return null;
  }
}
