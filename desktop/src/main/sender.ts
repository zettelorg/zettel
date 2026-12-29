/**
 * Who sent a message to the main process. It is answered from what Electron itself says about the
 * sender, never from what the message says: which window it came from, and which frame of that window.
 */
import type { WebFrameMain } from "electron";

import { isOwnPage, type Told } from "../shared/own.ts";

import type { ServerWindow, Shown } from "./windows.ts";

/** The sender of a message, as far as it decides anything. */
export interface Sender {
  /** What the window is for, or `null` if it is none of ours. */
  readonly window: Shown | null;
  /** The frame that sent it, or `null` if it is gone already. */
  readonly frame: Told | null;
}

/** What is asked of a frame to know whose it is. Only the page of a window has no frame around it. */
export type Frame = Pick<WebFrameMain, "url" | "origin"> & { readonly parent: unknown };

/** A frame as the browser tells of it: where it is, whose it is by its origin, and whether it is the page. */
export function toldOf(frame: Frame): Told {
  return { address: frame.url, origin: frame.origin, top: frame.parent === null };
}

/**
 * The window of a server whose own page sent this, or `null` for anybody else: a frame in the page, a
 * document that the server keeps in an origin of its own, a page of another place that the window shows
 * for a sign-in, and the screen that chooses a server.
 */
export function serverPage({ window, frame }: Sender): ServerWindow | null {
  if (frame === null || window === null || window.kind === "picker") return null;
  return isOwnPage(frame, window.server.address.origin) ? window : null;
}

/** Whether the screen that chooses a server sent this: its window, its own file, and no frame in it. */
export function pickerPage({ window, frame }: Sender, picker: string): boolean {
  return window?.kind === "picker" && frame?.top === true && frame.address === picker;
}
