/** Whether the keyboard has a Command key, which then does what Ctrl does elsewhere. */
export function isApple(): boolean {
  return /Mac|iPhone|iPad/.test(navigator.platform);
}

/** The key that goes with a letter for a shortcut, as it is printed: `${modKey()} K`. */
export function modKey(): string {
  return isApple() ? "⌘" : "Ctrl";
}
