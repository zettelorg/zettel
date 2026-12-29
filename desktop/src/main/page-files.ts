/** Which files the app serves as its own pages. */
import { PICKER_HOST, PICKER_SCHEME } from "../shared/picker.ts";

/** Every file that a page of the app may ask for, and what it is. Nothing else is given out. */
const FILES: ReadonlyMap<string, readonly [file: string, type: string]> = new Map([
  ["/index.html", ["picker/index.html", "text/html; charset=utf-8"]],
  ["/picker.css", ["picker/picker.css", "text/css; charset=utf-8"]],
  ["/tokens.css", ["picker/tokens.css", "text/css; charset=utf-8"]],
  ["/picker.js", ["picker/picker.js", "text/javascript; charset=utf-8"]],
  ["/icon.png", ["icons/icon.png", "image/png"]],
]);

/** The file for an address, if it is one of the list. */
export function fileFor(address: string): readonly [file: string, type: string] | null {
  if (!URL.canParse(address)) return null;
  const { protocol: scheme, host, pathname } = new URL(address);
  if (scheme !== `${PICKER_SCHEME}:` || host !== PICKER_HOST) return null;
  return FILES.get(pathname) ?? null;
}
