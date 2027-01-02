import { Skeleton } from "@/ui";
// Only what the editor calls these two: nothing of what shows a block is fetched for them.
import type { MERMAID } from "@/ui/shown/diagram/language";
import type { MATH } from "@/ui/shown/formula/language";
import type { UNKNOWN } from "@/ui/shown/html/height";

import type { Of } from "./leaves";

/**
 * The language of a diagram, and how high an HTML block is before it has said so: the editor's own
 * word and number, and `tsc` fails when they differ. They are written here once more because the
 * files that have them would be fetched by every reader.
 */
const LANGUAGE: typeof MERMAID = "mermaid";
const FORMULA: typeof MATH = "math";
const UNKNOWN_HEIGHT: typeof UNKNOWN = 120;

/** A block whose text is what somebody typed, to be read as code or shown as what it makes. */
export type Typed = Of<"code"> | Of<"html">;

/** What such a block is shown as. */
export type Shows = "html" | "diagram" | "formula";

export function showsOf(content: Typed): Shows {
  if (content.type === "html") return "html";
  return content.language === FORMULA ? "formula" : "diagram";
}

/** What each is called where something is said of it. */
export const CALLED: Record<Shows, string> = {
  html: "HTML block",
  diagram: "diagram",
  formula: "formula",
};

/** Such a block as code: HTML is its source, in the language that it is. */
export const sourceOf = (content: Typed): Of<"code"> =>
  content.type === "code"
    ? content
    : { type: "code", language: "html", long_lines: "wrap", text: content.text };

/**
 * Whether a block is shown as what it makes: the picture of a diagram, a formula, or HTML in its frame. Where
 * nothing is written, nothing is shown.
 */
export const isShown = (content: Typed): boolean =>
  content.text.trim() !== "" &&
  (content.type === "html" || [LANGUAGE, FORMULA].some((one) => one === content.language));

/**
 * In the place of what a block shows while that is on its way. The source is not shown meanwhile, so
 * nobody sees it turn into something else. HTML is as high as it is going to be, if it says so.
 */
export function Waiting({ content }: { content: Typed }) {
  const isHtml = content.type === "html";
  return (
    <div
      className="rb-code"
      role="status"
      aria-label={`Loading the ${CALLED[showsOf(content)]}`}
      aria-busy="true"
    >
      <div
        className={`rb-${showsOf(content)}-waiting`}
        style={isHtml ? { blockSize: content.height ?? UNKNOWN_HEIGHT } : undefined}
      >
        <Skeleton shape="block" className="h-full" />
      </div>
    </div>
  );
}
