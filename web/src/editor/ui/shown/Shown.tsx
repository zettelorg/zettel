import type { CodeHeadProps } from "../code/CodeHead";
import type { Store } from "../store";
import { FormulaBlock } from "./formula/FormulaBlock";
import { HtmlBlock } from "./html/HtmlBlock";
import type { ShownKind } from "./kind";
import { Diagram } from "./mermaid/Diagram";

import "./shown.css";

/** What a block of code is given that shows what the code makes. */
export interface ShownProps extends CodeHeadProps {
  /** Whether the source is open, for this person. */
  isOpen: Store<boolean>;
}

const PICTURES = {
  html: HtmlBlock,
  mermaid: Diagram,
  math: FormulaBlock,
} satisfies Record<ShownKind, unknown>;

export function Shown({ kind, ...part }: ShownProps & { kind: ShownKind }) {
  const Picture = PICTURES[kind];
  return <Picture {...part} />;
}
