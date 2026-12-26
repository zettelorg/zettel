import type { AnyExtension, Editor } from "@tiptap/core";

import { CaretBlockMark } from "./blocks/caretBlock";
import { Frames } from "./blocks/frames";
import { BlockPortals, createPortals } from "./blocks/portals";
import { BlockViews } from "./blocks/views";
import { FormatBar } from "./format/FormatBar";
import { LinkEditor } from "./format/LinkEditor";
import { createFormatState, Formatting } from "./format/range";
import { Handle } from "./handle/Handle";
import { createHandleState } from "./handle/held";
import { HandleHover } from "./handle/hover";
import { Layer, type LayerPart } from "./layer";
import { BlockSelecting } from "./select/selecting";
import { MarkdownShortcuts } from "./shortcuts";
import { type BlockMakers, slashSource } from "./slash/source";
import { Suggest, type Source } from "./suggest/suggest";
import { TableLook } from "./table/tableLook";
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
  const handle = createHandleState();
  const portals = createPortals();
  const format = createFormatState();
  const parts: readonly LayerPart[] = [
    { name: "blocks", Part: () => <BlockPortals portals={portals} /> },
    {
      name: "handle",
      Part: ({ editor }: { editor: Editor }) => <Handle editor={editor} state={handle} />,
    },
    {
      name: "format",
      Part: ({ editor }: { editor: Editor }) => <FormatBar editor={editor} state={format} />,
    },
    {
      name: "link",
      Part: ({ editor }: { editor: Editor }) => <LinkEditor editor={editor} state={format} />,
    },
    {
      name: "suggest",
      Part: ({ editor }: { editor: Editor }) => <SuggestMenu editor={editor} sources={sources} />,
    },
  ];
  return [
    BlockViews,
    CaretBlockMark,
    Frames,
    TableLook,
    MarkdownShortcuts,
    BlockSelecting,
    HandleHover.configure({ state: handle }),
    Formatting.configure({ state: format }),
    Suggest.configure({ sources }),
    Layer.configure({ parts }),
  ];
}
