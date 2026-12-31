/**
 * Whether nothing has the keyboard, as when what had it has gone from the screen. Whatever appears by itself may
 * take it only then.
 */
export const isFocusFree = (): boolean =>
  document.activeElement === null || document.activeElement === document.body;
