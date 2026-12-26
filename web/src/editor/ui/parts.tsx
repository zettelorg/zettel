import type { AnyExtension, Editor } from "@tiptap/core";

import { BlockSteps } from "./blocks/blockSteps";
import { CaretBlockMark } from "./blocks/caretBlock";
import { Frames } from "./blocks/frames";
import { BlockPortals, createPortals } from "./blocks/portals";
import { TodoKey } from "./blocks/todoKey";
import { BlockViews } from "./blocks/views";
import { codeBlockView } from "./code/CodeBlockView";
import { CodeHighlight } from "./code/highlight";
import { CodeKeys } from "./code/keys";
import { createFiles } from "./files/context";
import { FileBlocks } from "./files/fileBlocks";
import { pickFiles } from "./files/insert";
import type { FileStore } from "./files/store";
import { FormatBar } from "./format/FormatBar";
import { LinkEditor } from "./format/LinkEditor";
import { createFormatState, Formatting } from "./format/range";
import { Handle } from "./handle/Handle";
import { createHandleState } from "./handle/held";
import { HandleHover } from "./handle/hover";
import { OneHistory } from "./history";
import { Layer, type LayerPart } from "./layer";
import type { PageDirectory } from "./pages/directory";
import { PasteCleaning } from "./paste/paste";
import { pageBlockView, PageLinks } from "./pages/pageViews";
import { addSubpage, askForPage, pageSources } from "./pages/source";
import { BlockSelecting } from "./select/selecting";
import { MarkdownShortcuts } from "./shortcuts";
import { type BlockMakers, slashSource } from "./slash/source";
import { Suggest, type Source } from "./suggest/suggest";
import { SuggestMenu } from "./suggest/SuggestMenu";
import { TableLook } from "./table/tableLook";
import { SelectText } from "./text/selectText";
import { TypedLinks } from "./text/typedLinks";

/** What the blocks of a page need from the app around the editor. */
export interface BlockUiOptions {
  /** The pages of the workspace, for links to them. Without it, none are offered. */
  pages?: PageDirectory | null;
  /** The files of the page. Without it, pictures and files show their text and none can be added. */
  files?: FileStore | null;
}

type Part = LayerPart["Part"];

/** Every extension of this folder, and what each of them draws over the page. */
export function assemble({ pages = null, files = null }: BlockUiOptions = {}): AnyExtension[] {
  const uploads = createFiles(files);
  const makers: BlockMakers = {
    ...(files && {
      image: (editor: Editor) => pickFiles(editor, uploads, "image"),
      file: (editor: Editor) => pickFiles(editor, uploads, "file"),
    }),
    ...(pages && {
      pageLink: askForPage,
      subpage: (editor: Editor) => void addSubpage(editor, pages),
    }),
  };
  const sources: readonly Source[] = [slashSource(makers), ...(pages ? pageSources(pages) : [])];
  const handle = createHandleState();
  const portals = createPortals();
  const format = createFormatState();
  const drawn: Record<string, Part> = {
    blocks: () => <BlockPortals portals={portals} />,
    handle: ({ editor }) => <Handle editor={editor} state={handle} />,
    format: ({ editor }) => <FormatBar editor={editor} state={format} />,
    link: ({ editor }) => <LinkEditor editor={editor} state={format} />,
    suggest: ({ editor }) => <SuggestMenu editor={editor} sources={sources} />,
  };
  const parts = Object.entries(drawn).map(([name, Part]) => ({ name, Part }));
  const views = { pageBlock: pageBlockView(pages), codeBlock: codeBlockView(portals) };
  return [
    BlockViews.configure({ more: views }),
    PageLinks.configure({ pages }),
    CaretBlockMark,
    TodoKey,
    BlockSteps,
    Frames,
    TableLook,
    CodeHighlight,
    CodeKeys,
    MarkdownShortcuts,
    TypedLinks,
    SelectText,
    BlockSelecting,
    FileBlocks.configure({ context: uploads, portals }),
    PasteCleaning.configure({ files }),
    HandleHover.configure({ state: handle }),
    Formatting.configure({ state: format }),
    Suggest.configure({ sources }),
    OneHistory,
    Layer.configure({ parts }),
  ];
}
