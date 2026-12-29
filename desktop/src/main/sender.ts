/**
 * Who sent a message to the main process. It is answered from what Electron itself says about the
 * sender, never from what the message says: which window it came from, and which frame of that window.
 */
import type { ServerWindow, Shown } from "./windows.ts";

/** The sender of a message, as far as it decides anything. */
export interface Sender {
  /** What the window is for, or `null` if it is none of ours. */
  readonly window: Shown | null;
  /** The frame that sent it, or `null` if it is gone already. */
  readonly frame: { readonly address: string; readonly top: boolean } | null;
}

/**
 * The window of a server whose own page sent this, or `null` for anybody else: a frame in the page, a
 * page of another place that the window shows for a sign-in, and the screen that chooses a server.
 */
export function serverPage({ window, frame }: Sender): ServerWindow | null {
  if (frame?.top !== true || window === null || window.kind === "picker") return null;
  return window.server.address.holds(frame.address) ? window : null;
}

/** Whether the screen that chooses a server sent this: its window, its own file, and no frame in it. */
export function pickerPage({ window, frame }: Sender, picker: string): boolean {
  return window?.kind === "picker" && frame?.top === true && frame.address === picker;
}
