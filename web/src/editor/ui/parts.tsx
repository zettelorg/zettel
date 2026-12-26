import type { AnyExtension, Editor } from "@tiptap/core";

import { CaretBlockMark } from "./blocks/caretBlock";
import { BlockViews } from "./blocks/views";
import { Layer, type LayerPart } from "./layer";
import { MarkdownShortcuts } from "./shortcuts";
import { type BlockMakers, slashSource } from "./slash/source";
import { Suggest, type Source } from "./suggest/suggest";
import { SuggestMenu } from "./suggest/SuggestMenu";

const nothing = (): void => undefined;

/** Every extension of this folder, and what each of them draws over the page. */
export function assemble(): AnyExtension[] {
  const makers: BlockMakers = {
    image: nothing,
    file: nothing,
    pageLink: nothing,
    subpage: nothing,
  };
  const sources: readonly Source[] = [slashSource(makers)];
  const parts: readonly LayerPart[] = [
    {
      name: "suggest",
      Part: ({ editor }: { editor: Editor }) => <SuggestMenu editor={editor} sources={sources} />,
    },
  ];
  return [
    BlockViews,
    CaretBlockMark,
    MarkdownShortcuts,
    Suggest.configure({ sources }),
    Layer.configure({ parts }),
  ];
}
