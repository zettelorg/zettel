import { type AnyExtension, type Editor, Extension } from "@tiptap/core";

import type { KeptFolds } from "../flat/outlinePlugin";
import { BlockSteps } from "./blocks/blockSteps";
import { CaretBlockMark } from "./blocks/caretBlock";
import { Frames } from "./blocks/frames";
import { KeepPlaying } from "./shown/embed/playing";
import { BlockPortals, createPortals } from "./blocks/portals";
import { TodoKey } from "./blocks/todoKey";
import { TextBlockView } from "./blocks/textBlockView";
import { BlockViews, type MakeBlockView } from "./blocks/views";
import type { TextComments } from "./comments/talk";
import { codeBlockView } from "./code/CodeBlockView";
import { codeHighlight } from "./code/highlight";
import { CodeKeys } from "./code/keys";
import { contentsView } from "./contents/contentsView";
import type { FilesContext } from "./files/context";
import { FileBlocks } from "./files/fileBlocks";
import { lazyFiles, type LoadFiles, sharedFiles } from "./files/lazy";
import { pickFiles } from "./files/place";
import type { FileStore } from "./files/store";
import { type LazyFormat, lazyFormat, type LoadFormat, sharedFormat } from "./format/lazy";
import { formulas } from "./formula/later";
import { createFormatState, Formatting } from "./format/range";
import { Bar, Links } from "./format/shown";
import { createHandleState } from "./handle/held";
import { HandleHover } from "./handle/hover";
import { type LoadHandle, sharedHandle } from "./handle/lazy";
import { HandleShown } from "./handle/shown";
import { createHelpDesk, helpBelow, type HelpDesk } from "./help/desk";
import { type LazyHelp, type LoadHelp, sharedHelp } from "./help/lazy";
import { HelpShown } from "./help/shown";
import type { TextHelp } from "./help/talk";
import { OneHistory } from "./history";
import { drawnLater } from "./drawnLater";
import { Layer, type LayerPart } from "./layer";
import { type Lazy, lazily } from "./lazy";
import { PlaceStays, ViewStays } from "./viewStays";
import type { PageDirectory } from "./pages/directory";
import { PasteCleaning } from "./paste/paste";
import { pageBlockView, PageLinks } from "./pages/pageViews";
import { addSubpage, askForPage, chosenDatabase, pageSources } from "./pages/source";
import type { DatabasePlaces } from "./rows/places";
import { RowsKeys, rowsView } from "./rows/rowsView";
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
import { FirstPlace } from "./text/firstPlace";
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
  /** Where the headings that this person has folded are kept. Without it, every one begins open. */
  folds?: KeptFolds | null;
  /** The comments on the page. Without them no words stand out and none can be commented on. */
  comments?: TextComments | null;
  /** Where the rows of databases are shown in the text. Without it, such a block is a link. */
  databases?: DatabasePlaces | null;
  /** Whoever helps with the text. Without them nothing of it is offered. */
  help?: TextHelp | null;
  /** Fetches what draws that help, a file of its own that is asked for with the first help. */
  loadHelp?: LoadHelp;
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
function pageMakers(pages: PageDirectory | null, places: DatabasePlaces | null): BlockMakers {
  if (pages === null) return {};
  const { createSubpage, createDatabase } = pages;
  return {
    pageLink: askForPage,
    subpage: (editor) => void addSubpage(editor, createSubpage),
    ...(createDatabase &&
      places && {
        database: (editor) =>
          void addSubpage(
            editor,
            createDatabase,
            "databaseBlock",
            "The database could not be made",
          ),
        databaseView: (editor) =>
          void addSubpage(
            editor,
            () => chosenDatabase(editor, places),
            "databaseBlock",
            "The database could not be added",
          ),
      }),
  };
}

/** What the menu of blocks has besides, while there is help with the text. */
const helpMakers = (desk: HelpDesk | null) => (): BlockMakers => {
  if (desk === null) return {};
  desk.help.want();
  if (desk.help.standing().is === "off") return {};
  return {
    goOn: (editor) => void helpBelow(editor, desk, "continue"),
    write: (editor) => void helpBelow(editor, desk, null),
  };
};

/** A part that is fetched in the way that a page says, or in that of every page. */
const lazyOf = <Parts,>(load: (() => Promise<Parts>) | undefined, shared: Lazy<Parts>) =>
  load ? lazily(load) : shared;

/** Help with the text of one page, and its card. */
function helpWith(help: TextHelp | null, load: LoadHelp | undefined, names: PageDirectory | null) {
  const desk = help && createHelpDesk(help, names);
  const helpLazy = lazyOf(load, sharedHelp);
  const drawnHelp: Record<string, Part> = desk
    ? { help: ({ editor }) => <HelpShown editor={editor} desk={desk} lazy={helpLazy} /> }
    : {};
  return { desk, helpLazy, drawnHelp };
}

/** An open card is beside the text, as the bar is, and the same key leads to it: it is there in place of the bar. */
const cardKey = (desk: HelpDesk): AnyExtension =>
  Extension.create({
    name: "helpKey",
    // Before the bar.
    priority: 110,
    addKeyboardShortcuts: () => ({
      "Alt-F10": () => {
        const enter = desk.enter.get();
        enter?.();
        return enter !== null;
      },
    }),
  });

/** The marked words stand out while somebody has help with them. */
const helped = (desk: HelpDesk | null, lazy: LazyHelp): AnyExtension[] =>
  desk === null
    ? []
    : [
        cardKey(desk),
        drawnLater("help", {
          wanted: () => true,
          load: (editor) =>
            new Promise((resolve) => {
              lazy.whenHere(({ helpDrawing }) => resolve(helpDrawing(editor)));
            }),
        }),
      ];

/** Every extension of this folder, and what each of them draws over the page. */
export function assemble(options: BlockUiOptions = {}): AnyExtension[] {
  const { pages = null, files = null, links = null, comments = null } = options;
  const { help = null, databases = null } = options;
  const { loadFiles, loadFormat, loadHandle, loadShown, loadHelp } = options;
  const uploads: FilesContext = { files };
  const lazy = loadFiles ? lazyFiles(loadFiles) : sharedFiles;
  const makers: BlockMakers = {
    ...(files && {
      image: (editor: Editor) => pickFiles(editor, uploads, "image", lazy),
      file: (editor: Editor) => pickFiles(editor, uploads, "file", lazy),
    }),
    ...pageMakers(pages, databases),
  };
  // The menu of blocks begins to fetch what its entries for pictures and files open.
  const { desk, helpLazy, drawnHelp } = helpWith(help, loadHelp, pages);
  const prepare = { image: lazy.want, file: lazy.want, goOn: helpLazy.want, write: helpLazy.want };
  const blocks = slashSource(makers, prepare, offersKind(links), helpMakers(desk));
  const sources: readonly Source[] = [blocks, ...(pages ? pageSources(pages) : [])];
  const handle = createHandleState();
  const portals = createPortals();
  const format = createFormatState();
  const formatLazy = loadFormat ? lazyFormat(loadFormat) : sharedFormat;
  const handleLazy = lazyOf(loadHandle, sharedHandle);
  const drawn: Record<string, Part> = {
    blocks: () => <BlockPortals portals={portals} />,
    handle: ({ editor }) => (
      <HandleShown editor={editor} state={handle} lazy={handleLazy} menu={formatLazy} />
    ),
    format: ({ editor }) => <Bar editor={editor} state={format} lazy={formatLazy} desk={desk} />,
    link: ({ editor }) => <Links editor={editor} state={format} lazy={formatLazy} links={links} />,
    ...drawnHelp,
    suggest: ({ editor }) => <SuggestMenu editor={editor} sources={sources} lazy={formatLazy} />,
  };
  const parts = Object.entries(drawn).map(([name, Part]) => ({ name, Part }));
  const shown = lazyOf(loadShown, sharedShown);
  const showing = links && linkShowing(portals, shown, links);
  const views: Record<string, MakeBlockView> = {
    pageBlock: pageBlockView(pages),
    databaseBlock: rowsView(databases, pages),
    contents: contentsView(portals, pages),
    codeBlock: codeBlockView(portals, { format: formatLazy, shown }),
    ...(showing && { textBlock: (props) => new TextBlockView(props, showing) }),
  };
  return [
    ViewStays,
    FirstPlace,
    PlaceStays,
    BlockViews.configure({ more: views }),
    PageLinks.configure({ pages }),
    RowsKeys,
    ...commented(comments, formatLazy),
    ...helped(desk, helpLazy),
    CaretBlockMark,
    TodoKey,
    BlockSteps,
    Frames,
    KeepPlaying,
    TableLook,
    formulas(),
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
