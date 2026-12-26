import { Fragment } from "react";

import type { TextPart } from "@/api/types";

/**
 * Text with what somebody looked for marked in it. This is the only place that marks a match,
 * whoever found it: the server in the text of a page, or this browser in a title.
 */
export function TextParts({ parts }: { parts: readonly TextPart[] }) {
  // Pieces never change places: a text is drawn anew when its marks change.
  return parts.map(({ text, emphasis }, at) =>
    emphasis === "matched" ? <mark key={at}>{text}</mark> : <Fragment key={at}>{text}</Fragment>,
  );
}
