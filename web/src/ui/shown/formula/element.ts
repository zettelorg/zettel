import "temml/dist/Temml-Local.css";
import "@fontsource/stix-two-math";
import "./formula.css";

import { ask, knownOf, type Read, wordsOf } from "./formulas";
import type { Piece, Wanted } from "./protocol";
import { keepInReach } from "./reach";

const MATHML = "http://www.w3.org/1998/Math/MathML";

/** The element of a piece. Its name, its attributes and its styles are on the list of `allowed.ts`. */
function nodeOf(piece: Piece): Node {
  if (typeof piece === "string") return document.createTextNode(piece);
  const element = document.createElementNS(MATHML, piece.tag);
  for (const [name, value] of piece.attributes) element.setAttribute(name, value);
  if (
    piece.style.length > 0 &&
    "style" in element &&
    element.style instanceof CSSStyleDeclaration
  ) {
    for (const [name, value] of piece.style) element.style.setProperty(name, value);
  }
  element.append(...piece.children.map(nodeOf));
  return element;
}

/** The source as it is, while the formula is on its way and wherever it cannot be drawn. */
function sourceOf(source: string): HTMLElement {
  const code = document.createElement("code");
  code.textContent = source;
  return code;
}

function fill(place: HTMLElement, { source }: Wanted, read: Read | null): void {
  const isDrawn = read?.is === "read";
  // One that could not be read here can be as right as any other.
  place.toggleAttribute("data-mistaken", read?.is === "mistaken");
  place.title = read === null || isDrawn ? "" : wordsOf(read);
  place.replaceChildren(...(isDrawn ? read.pieces.map(nodeOf) : [sourceOf(source)]));
}

/**
 * Draws a formula into an element, and again when it has come. `tell` hears what came of it. Returns how to stop.
 *
 * Nothing that a formula draws leaves the element: it can ask for lengths and for places of its own, and the page around
 * it is not its.
 */
export function drawInto(
  place: HTMLElement,
  wanted: Wanted,
  tell: (read: Read) => void = () => undefined,
): () => void {
  const now = knownOf(wanted);
  const leave = keepInReach(place);
  fill(place, wanted, now);
  if (now !== null) {
    tell(now);
    return leave;
  }
  let isOver = false;
  const { read, drop } = ask(wanted);
  void read.then((came) => {
    if (isOver) return;
    fill(place, wanted, came);
    tell(came);
  });
  return () => {
    isOver = true;
    drop();
    leave();
  };
}
