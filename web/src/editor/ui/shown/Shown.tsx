import type { PageId } from "@/api/types";

import type { CodeHeadProps } from "../code/CodeHead";
import type { Store } from "../store";
import { HtmlBlock } from "./html/HtmlBlock";
import type { ShownKind } from "./kind";
import { Diagram } from "./mermaid/Diagram";

import "./shown.css";

/** What a block of code is given that shows what the code makes. */
export interface ShownProps extends CodeHeadProps {
  /** Whether the source is open, for this person. */
  isOpen: Store<boolean>;
  /** The page that the block is on, or `null` in a document that is on no server. */
  page: PageId | null;
}

const PICTURES = { html: HtmlBlock, mermaid: Diagram } satisfies Record<ShownKind, unknown>;

export function Shown({ kind, ...part }: ShownProps & { kind: ShownKind }) {
  const Picture = PICTURES[kind];
  return <Picture {...part} />;
}
