import type { Inline } from "@/api/types";
import { type BlockSources, BlockText, InlineText } from "@/features/blocks";

interface SaidProps {
  text: readonly Inline[];
  sources: BlockSources;
}

/**
 * What a comment says, drawn as a line of a page is. It is a block of its own with a direction of
 * its own, so that nothing in it, whichever way it runs, turns what stands beside it.
 */
export function Said({ text, sources }: SaidProps) {
  return (
    <BlockText className="cm-said">
      <p dir="auto" className="rb-text">
        <InlineText text={text} sources={sources} />
      </p>
    </BlockText>
  );
}
