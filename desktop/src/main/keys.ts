/** The keys of the shortcut that opens quick capture, and what to say about them. */
import type { ShortcutState } from "../shared/picker.ts";

import { CAPTURE, PROGRAM } from "./cli.ts";

/** What a process is started on and with, as far as the shortcut depends on it. */
export interface Desktop {
  readonly platform: NodeJS.Platform;
  readonly env: Readonly<Record<string, string | undefined>>;
}

/**
 * The keys. With Option, Shift and a letter a Mac types a character, and so does a PC with AltGr, which is
 * Control and Alt: neither may be taken from every program.
 */
export function keysFor(platform: NodeJS.Platform): string {
  return platform === "darwin" ? "Control+Alt+N" : "Alt+Shift+N";
}

/** The same keys as a person reads them. */
export function keysShown(platform: NodeJS.Platform): string {
  return platform === "darwin" ? "Control+Option+N" : "Alt+Shift+N";
}

/**
 * How a menu names the keys beside "Quick capture". The system has them already, so the menu must not take
 * them a second time. A line under the label is for macOS alone; elsewhere they stand where the keys of an
 * item stand, as keys that the menu does not register.
 */
export function keysInMenu(
  platform: NodeJS.Platform,
  keys: string,
):
  | { readonly sublabel: string }
  | { readonly accelerator: string; readonly registerAccelerator: false } {
  return platform === "darwin"
    ? { sublabel: keys }
    : { accelerator: keys, registerAccelerator: false };
}

/**
 * What opens quick capture when the keys do not: a person types it, or gives it a key in the settings of
 * the desktop. A package of Linux puts the program where a shell finds it by its name. An AppImage is a
 * file wherever its owner keeps it, and says where; on the other systems the program is named by its place.
 */
export function captureCommand({ platform, env }: Desktop, program: string): string {
  // A program that an AppImage started has the name of that file too, though it is another one's. Only the
  // program that lies in the folder where an AppImage is opened is of that AppImage.
  const opened = env["APPDIR"] ?? "";
  const ours = platform === "linux" && opened !== "" && program.startsWith(`${opened}/`);
  const image = ours ? (env["APPIMAGE"] ?? "") : "";
  if (platform === "linux" && image === "") return `${PROGRAM} ${CAPTURE}`;
  return `"${image === "" ? program : image}" ${CAPTURE}`;
}

/**
 * Whether a click on the tray icon shows the app. Not on a Mac: there a click opens the menu of the icon
 * and is told as a click as well, so the window would come up over whatever the person was doing each time
 * they went for "Quick capture" or "Quit Zettel". The menu has "Open Zettel" for it.
 */
export function clickShows(platform: NodeJS.Platform): boolean {
  return platform !== "darwin";
}

/** Whether windows are shown through Wayland, where a program cannot take a key by itself. */
function onWayland({ platform, env }: Desktop): boolean {
  if (platform !== "linux") return false;
  return env["XDG_SESSION_TYPE"] === "wayland" || (env["WAYLAND_DISPLAY"] ?? "") !== "";
}

/**
 * What to tell a person, from what the system answered. On Wayland the answer is "yes" whether or not
 * the desktop will ever send the key, so there it only says that it was asked for.
 */
export function stateAfter(taken: boolean, desktop: Desktop): ShortcutState {
  if (!taken) return "taken";
  return onWayland(desktop) ? "asked" : "registered";
}
