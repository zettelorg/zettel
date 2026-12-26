import { all, unwrap } from "./dom";

/** A box in front of an item, and whether it is ticked. `null` when the item has none. */
type ReadBox = (item: HTMLElement) => boolean | null;

/** GitHub, Trilium and everybody who writes a real checkbox. */
const realBox: ReadBox = (item) => {
  const box = item.querySelector<HTMLInputElement>('input[type="checkbox"]');
  if (box?.closest("li") !== item) return null;
  const isChecked = box.checked || box.hasAttribute("checked");
  box.remove();
  for (const label of all(item, "label")) unwrap(label);
  return isChecked;
};

/** Google Docs: the item says it is a checkbox, and shows a picture of one. */
const docsBox: ReadBox = (item) => {
  if (item.getAttribute("role") !== "checkbox") return null;
  for (const picture of all(item, 'img[role="checkbox"], img[aria-roledescription]')) {
    picture.remove();
  }
  return item.getAttribute("aria-checked") === "true";
};

/** Notion's files: a `div` that is drawn as a box. */
const notionBox: ReadBox = (item) => {
  const box = item.querySelector(":scope > div.checkbox");
  if (!box) return null;
  box.remove();
  return box.classList.contains("checkbox-on");
};

const BRACKETS = /^\s*\[([ xX]?)\]\s+/u;

/** Markdown that was copied as text: "[x] done". */
const typedBox: ReadBox = (item) => {
  const first = item.firstChild;
  const match = first?.nodeType === Node.TEXT_NODE ? BRACKETS.exec(first.nodeValue ?? "") : null;
  if (!first || !match) return null;
  first.nodeValue = (first.nodeValue ?? "").slice(match[0].length);
  return match[1]?.toLowerCase() === "x";
};

const BOXES: readonly ReadBox[] = [realBox, docsBox, notionBox, typedBox];

/** A ticked item is drawn struck through by us. Text that also says so would be struck twice. */
function unstrike(item: HTMLElement): void {
  for (const element of all(item, "[style]")) {
    if (element.closest("li") !== item) continue;
    if (!element.style.textDecoration.includes("line-through")) continue;
    element.style.removeProperty("text-decoration");
    element.style.removeProperty("text-decoration-line");
  }
}

/**
 * Makes every list item with a box a to-do. The item stays a list item, so it keeps the depth of
 * its list; `data-kind` and `data-checked` are what our own blocks say, and win over the list.
 */
export function markTodos(root: HTMLElement): void {
  for (const item of all(root, "li")) {
    let isChecked: boolean | null = null;
    for (const read of BOXES) {
      isChecked ??= read(item);
    }
    if (isChecked === null) continue;
    item.dataset["kind"] = "todo";
    if (!isChecked) continue;
    item.dataset["checked"] = "true";
    unstrike(item);
  }
}
