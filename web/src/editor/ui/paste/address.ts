import { parseHref } from "../../schema/href";

const EMAIL = /^[^\s@/:]+@[^\s@/:]+\.[^\s@/:.]{2,}$/u;
const HOST = String.raw`(?:[a-z\d](?:[a-z\d-]*[a-z\d])?\.)+[a-z]{2,}(?::\d+)?`;
/** "www.example.org", or a host with something behind it: "example.org/path". */
const PLAIN = new RegExp(String.raw`^(?:www\.${HOST}(?:[/?#]\S*)?|${HOST}[/?#]\S*)$`, "iu");
/** A host alone. "notes.txt" looks the same, so only somebody who means an address is believed. */
const BARE = new RegExp(`^${HOST}$`, "iu");

/**
 * - `pasted`: the text came from elsewhere, and may be a file name or a version number.
 * - `typed`: the person wrote it into a field that asks for an address.
 */
export type Trust = "pasted" | "typed";

/**
 * The address that a piece of text is, if it is exactly one address that a link may lead to.
 * "www.example.org" and "example.org/path" get `https://`, an e-mail address gets `mailto:`.
 */
export function asAddress(text: string, trust: Trust = "pasted"): string | null {
  const typed = text.trim();
  if (typed === "" || /\s/u.test(typed)) return null;
  const whole = parseHref(typed);
  if (whole !== null) return whole;
  if (EMAIL.test(typed)) return parseHref(`mailto:${typed}`);
  const isHost = PLAIN.test(typed) || (trust === "typed" && BARE.test(typed));
  return isHost ? parseHref(`https://${typed}`) : null;
}
