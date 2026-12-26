import { all, holding, styleText } from "./dom";

const LIST = /mso-list:\s*\w+\s+level(\d+)/iu;
const SIGN = /mso-list:\s*Ignore/iu;
/** "1.", "a)", "iv." and the like: the sign of a list that counts. */
const COUNTS = /^(?:\d+|[a-z]{1,4})[.)]$/iu;

/** Takes the typed-out bullet or number away, and says what it was. */
function takeSign(paragraph: HTMLElement): string {
  const sign = all(paragraph, "span").find((span) => SIGN.test(styleText(span)));
  if (!sign) return "";
  const text = sign.textContent.replace(/[\s\u00a0]/gu, "");
  // Word wraps the sign in a span for its font, which holds nothing else.
  const wrapper = sign.parentElement;
  const hasMore = wrapper === paragraph || wrapper?.textContent !== sign.textContent;
  (hasMore ? sign : wrapper).remove();
  return text;
}

/**
 * Word has no lists in its HTML: an item is a paragraph whose style names a list and a level, with
 * the bullet typed in front of the text. Each becomes an item of ours at that depth.
 */
export function readWordLists(root: HTMLElement): void {
  for (const paragraph of all(root, "p[style]")) {
    const [, level] = LIST.exec(styleText(paragraph)) ?? [];
    if (level === undefined) continue;
    const sign = takeSign(paragraph);
    const item = holding(paragraph, "div");
    item.dataset["kind"] = COUNTS.test(sign) ? "numbered" : "bulleted";
    item.dataset["indent"] = String(Math.max(Number(level) - 1, 0));
    paragraph.replaceWith(item);
  }
}
