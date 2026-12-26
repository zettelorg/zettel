import type { MouseEvent } from "react";

/**
 * For a button whose click cannot be taken back and that may have just arrived under the pointer:
 * a row that moved up when the one above it went, a dialog that opened where another button was.
 * The second click of a double click was meant for what was there before, so it does nothing.
 * A click by keyboard is always a single one.
 */
export function onSingleClick(act: () => void): (event: MouseEvent) => void {
  return (event) => {
    if (event.detail <= 1) act();
  };
}
