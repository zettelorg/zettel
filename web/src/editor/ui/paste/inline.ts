import { colourIn } from "./colours";
import { all, classesOf, holding, unwrap } from "./dom";

/** A link is drawn as one. Google Docs also underlines its words, which would underline them twice. */
function plainLinks(root: HTMLElement): void {
  for (const link of all(root, "a[href]")) {
    for (const underlined of all(link, "u")) unwrap(underlined);
    for (const element of [link, ...all(link, "[style]")]) {
      const decoration = element.style.textDecoration;
      if (!decoration.includes("underline")) continue;
      element.style.removeProperty("text-decoration-line");
      element.style.textDecoration = decoration.includes("line-through") ? "line-through" : "none";
    }
  }
}

const FIXED_WIDTH = /mono|courier|consolas|menlo/iu;

/** Words in a typewriter font are code: Google Docs has no other way to say so. */
function fixedWidthAsCode(root: HTMLElement): void {
  for (const span of all(root, "span[style]")) {
    if (!FIXED_WIDTH.test(span.style.fontFamily) || span.closest("pre, code")) continue;
    span.replaceWith(holding(span, "code"));
  }
}

/** Notion's highlights: "highlight-blue" colours the words, "highlight-blue_background" what is behind them. */
function readHighlights(root: HTMLElement): void {
  for (const mark of all(root, 'mark[class*="highlight-"]')) {
    const name = classesOf(mark).find((one) => one.startsWith("highlight-")) ?? "";
    const colour = colourIn(name);
    const span = holding(mark, "span");
    if (colour) span.dataset[name.includes("background") ? "background" : "text"] = colour;
    mark.replaceWith(span);
  }
}

/** What stands in a line of text and other programs say in their own way. */
export function readInline(root: HTMLElement): void {
  plainLinks(root);
  fixedWidthAsCode(root);
  readHighlights(root);
}
