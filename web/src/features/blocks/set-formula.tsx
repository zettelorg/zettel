import { Formula } from "@/ui/shown/formula/Formula";

import type { LeafProps } from "./leaves";

/** A formula on a line of its own, as what it says. One with a mistake in it is its source, with what is wrong. */
export const SetFormula = ({ content }: LeafProps<"code">) => (
  <Formula source={content.text} isDisplay />
);
