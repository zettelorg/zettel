import type { AnyExtension, Editor } from "@tiptap/core";

import { BlockSteps } from "./blocks/blockSteps";
import { CaretBlockMark } from "./blocks/caretBlock";
import { Frames } from "./blocks/frames";
import { BlockPortals, createPortals } from "./blocks/portals";
import { TodoKey } from "./blocks/todoKey";
import { TextBlockView } from "./blocks/textBlockView";
import { BlockViews, type MakeBlockView } from "./blocks/views";
import type { TextComments } from "./comments/talk";
import { codeBlockView } from "./code/CodeBlockView";
import { codeHighlight } from "./code/highlight";
import { CodeKeys } from "./code/keys";
import type { FilesContext } from "./files/context";
import { FileBlocks } from "./files/fileBlocks";
import { lazyFiles, type LoadFiles, sharedFiles } from "./files/lazy";
import { pickFiles } from "./files/place";
import type { FileStore } from "./files/store";
import { type LazyFormat, lazyFormat, type LoadFormat, sharedFormat } from "./format/lazy";
import { createFormatState, Formatting } from "./format/range";
import { Bar, Links } from "./format/shown";
import { createHandleState } from "./handle/held";
import { HandleHover } from "./handle/hover";
import { type LoadHandle, sharedHandle } from "./handle/lazy";
import { HandleShown } from "./handle/shown";
import { OneHistory } from "./history";
import { drawnLater } from "./drawnLater";
import { Layer, type LayerPart } from "./layer";
import { lazily } from "./lazy";
import type { PageDirectory } from "./pages/directory";
import { PasteCleaning } from "./paste/paste";
import { pageBlockView, PageLinks } from "./pages/pageViews";
import { addSubpage, askForPage, pageSources } from "./pages/source";
import { BlockSelecting } from "./select/selecting";
import { MarkdownShortcuts } from "./shortcuts";
import { type LoadShown, sharedShown } from "./shown/lazy";
import type { LinkShows } from "./shown/link/links";
import { linkShowing } from "./shown/link/linkView";
import { LinkKey } from "./shown/link/keys";
import { LinkOffers, offersKind } from "./shown/link/offered";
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
  /**
   * Fetches what draws pictures and files and puts them on the page. It is a file of its own, which
   * a page without pictures and files never asks for. Without it, the one every page fetches.
   */
  loadFiles?: LoadFiles;
  /**
   * Fetches what draws the bar over marked text, the link editor and the entries of a block's
   * menu. It is a file of its own, which a page fetches when it has nothing else to do, or when
   * one of them is first needed. Without it, the one every page fetches.
   */
  loadFormat?: LoadFormat;
  /**
   * Fetches what draws the handle beside a block and drags blocks by it. It is a file of its own,
   * which a page fetches as soon as it stands. Without it, the one every page fetches.
   */
  loadHandle?: LoadHandle;
  /**
   * Fetches what shows HTML and diagrams, and links as previews or players. It is a file of its own,
   * which a page without such a block never asks for. Without it, the one every page fetches.
   */
  loadShown?: LoadShown;
  /**
   * What is known of where the links of the page lead. Without it, a line that is one link is that
   * link, whatever its kind says.
   */
  links?: LinkShows | null;
  /** The comments on the page. Without them no words stand out and none can be commented on. */
  comments?: TextComments | null;
}

type Part = LayerPart["Part"];

/**
 * The words with comments on them, drawn once the bar over marked text is there, which begins one.
 * None where the page has no comments.
 */
const commented = (comments: TextComments | null, lazy: LazyFormat): AnyExtension[] =>
  comments === null
    ? []
    : [
        drawnLater("comments", {
          wanted: () => true,
          load: (editor) =>
            new Promise((resolve) => {
              lazy.whenHere(({ commentDrawing }) => resolve(commentDrawing(editor, comments)));
            }),
        }),
      ];

/** What makes a page from the text, or a link to one, where the pages are known. */
function pageMakers(pages: PageDirectory | null): BlockMakers {
  if (pages === null) return {};
  const { createSubpage, createDatabase, open } = pages;
  return {
    pageLink: askForPage,
    subpage: (editor) => void addSubpage(editor, createSubpage),
    // The rows of a database are written on its own page, so it is opened there.
    ...(createDatabase && { database: (editor) => void addSubpage(editor, createDatabase, open) }),
  };
}

/** Every extension of this folder, and what each of them draws over the page. */
export function assemble(options: BlockUiOptions = {}): AnyExtension[] {
  const { pages = null, files = null, links = null, comments = null } = options;
  const { loadFiles, loadFormat, loadHandle, loadShown } = options;
  const uploads: FilesContext = { files };
  const lazy = loadFiles ? lazyFiles(loadFiles) : sharedFiles;
  const makers: BlockMakers = {
    ...(files && {
      image: (editor: Editor) => pickFiles(editor, uploads, "image", lazy),
      file: (editor: Editor) => pickFiles(editor, uploads, "file", lazy),
    }),
    ...pageMakers(pages),
  };
  // The menu of blocks begins to fetch what its entries for pictures and files open.
  const blocks = slashSource(makers, { image: lazy.want, file: lazy.want }, offersKind(links));
  const sources: readonly Source[] = [blocks, ...(pages ? pageSources(pages) : [])];
  const handle = createHandleState();
  const portals = createPortals();
  const format = createFormatState();
  const formatLazy = loadFormat ? lazyFormat(loadFormat) : sharedFormat;
  const handleLazy = loadHandle ? lazily(loadHandle) : sharedHandle;
  const drawn: Record<string, Part> = {
    blocks: () => <BlockPortals portals={portals} />,
    handle: ({ editor }) => (
      <HandleShown editor={editor} state={handle} lazy={handleLazy} menu={formatLazy} />
    ),
    format: ({ editor }) => <Bar editor={editor} state={format} lazy={formatLazy} />,
    link: ({ editor }) => <Links editor={editor} state={format} lazy={formatLazy} links={links} />,
    suggest: ({ editor }) => <SuggestMenu editor={editor} sources={sources} />,
  };
  const parts = Object.entries(drawn).map(([name, Part]) => ({ name, Part }));
  const shown = loadShown ? lazily(loadShown) : sharedShown;
  const showing = links && linkShowing(portals, shown, links);
  const views: Record<string, MakeBlockView> = {
    pageBlock: pageBlockView(pages),
    codeBlock: codeBlockView(portals, { format: formatLazy, shown }),
    ...(showing && { textBlock: (props) => new TextBlockView(props, showing) }),
  };
  return [
    BlockViews.configure({ more: views }),
    PageLinks.configure({ pages }),
    ...commented(comments, formatLazy),
    CaretBlockMark,
    TodoKey,
    BlockSteps,
    Frames,
    TableLook,
    codeHighlight(),
    CodeKeys,
    MarkdownShortcuts,
    TypedLinks,
    SelectText,
    BlockSelecting,
    FileBlocks.configure({ context: uploads, portals, lazy }),
    PasteCleaning.configure({ files, lazy }),
    HandleHover.configure({ state: handle, lazy: handleLazy }),
    Formatting.configure({ state: format, lazy: formatLazy }),
    Suggest.configure({ sources }),
    LinkOffers.configure({ links }),
    LinkKey,
    OneHistory,
    Layer.configure({ parts }),
  ];
}
