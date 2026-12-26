import type { ReturnPath } from "@/api/types";
import { safeNext } from "@/lib/local-path";

/** The start page, or anything in a workspace, the account or the server's administration. */
const places = /^\/(?:$|(?:w|account|admin)\/)/;

/** Visible ASCII, which is all an address holds once it is written the way a browser sends it. */
const sendable = /^[\x21-\x7e]+$/;

/** `.` and `..`, also with the dots escaped: a browser walks up at these. */
const isDotSegment = (segment: string) => /^(?:\.|%2e){1,2}$/i.test(segment);

/**
 * Where a provider sends somebody back to, from a path of this app that anyone could have written:
 * the page they were on, or the one they were on their way to. It mirrors the server's rule for a
 * `ReturnPath` (`is_return_path` in crates/api/src/text.rs), so that a start is never refused over
 * it. A path the server would not take gives the start page instead, which leads on from there.
 */
export function returnPath(raw: string): ReturnPath {
  if (raw.split(/[/?#]/).some(isDotSegment)) return "/";
  // Written as the browser sends it: a title in the path arrives escaped.
  const href = safeNext(raw)?.href ?? "/";
  const taken =
    href.length <= 500 &&
    places.test(href) &&
    sendable.test(href) &&
    !href.includes("//") &&
    !href.includes("\\");
  return taken ? href : "/";
}
