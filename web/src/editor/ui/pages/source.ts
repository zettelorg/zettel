import type { Editor, JSONContent } from "@tiptap/core";
import type { EditorState } from "@tiptap/pm/state";

import type { PageId } from "@/api/types";
import { showToast } from "@/ui";

import { createRandomId } from "../../schema/ids";
import { focusText } from "../../focusText";
import { type FlatBlock, idOf, indexAt, readBlocks } from "../../flat/model";
import type { PersonEntry } from "../people/directory";
import type { DatabasePlaces } from "../rows/places";
import { asOneStep, canEdit, runAsStep, type StepName } from "../steps";
import type { Entry, Source } from "../suggest/suggest";
import { type PageDirectory, type PageEntry, UNTITLED } from "./directory";

/** Puts a piece where the words were typed, with a space to go on behind it, as one step. */
const putting =
  (step: StepName, piece: () => JSONContent): Entry["pick"] =>
  (asked, editor) => {
    asOneStep(editor, step, () => {
      focusText(editor);
      editor
        .chain()
        .insertContentAt(asked, [piece(), { type: "text", text: " " }])
        .scrollIntoView()
        .run();
    });
  };

const toEntry = ({ id, title, icon, isDatabase = false, place }: PageEntry): Entry => ({
  id,
  label: title || UNTITLED,
  group: "Pages",
  look: { is: "page", icon, isDatabase, place },
  shortcut: null,
  pick: putting("pageLink", () => ({ type: "pageLink", attrs: { pageId: id } })),
});

const toPerson = ({ id, name, hint }: PersonEntry): Entry => ({
  id,
  label: name,
  group: "People",
  look: { is: "person", hint },
  shortcut: null,
  // Each mention has a name of its own: the same person twice is two mentions.
  pick: putting("mention", () => ({
    type: "mention",
    attrs: { id: createRandomId(), userId: id },
  })),
});

/**
 * The menus behind "[[" and "@": the pages of the workspace, found by their titles, and behind "@"
 * its people first, as far as they are known.
 */
export function pageSources(pages: PageDirectory): Source[] {
  const { people } = pages;
  const found = (query: string) => pages.search(query).map(toEntry);
  return [
    { name: "pages", sign: "[[", label: "Pages", entries: found },
    {
      name: "people",
      sign: "@",
      label: "People and pages",
      entries: (query) => [...(people?.search(query).map(toPerson) ?? []), ...found(query)],
    },
  ];
}

/** Opens the menu of pages at the caret, as if "[[" had been typed. Not on a page that may only be read. */
export const askForPage = (editor: Editor): void => {
  if (!canEdit(editor)) return;
  focusText(editor);
  editor.chain().insertContent("[[").scrollIntoView().run();
};

/** The database that the person chooses in a dialog of the app. Whoever gives up is in the text again. */
export const chosenDatabase = (
  editor: Editor,
  { choosing }: DatabasePlaces,
): Promise<PageId | null> =>
  new Promise((resolve) => {
    choosing.set((chosen) => {
      choosing.set(null);
      resolve(chosen);
      if (chosen === null && !editor.isDestroyed) focusText(editor);
    });
  });

/** The block of the page that the selection begins in: for a caret in a table, the table. */
function blockAt({ doc, selection }: EditorState): FlatBlock | null {
  return readBlocks(doc)[indexAt(doc, selection.from)] ?? null;
}

/**
 * "Sub-page": the page is made first, and its block only when there is a page to show. The block
 * goes beside the one it was asked in, found by its id. Nobody waits for the page: the person may
 * be writing elsewhere when it is there.
 */
export async function addSubpage(
  editor: Editor,
  /** `null`: the person wants none after all. */
  make: () => Promise<PageId | null>,
  as: "pageBlock" | "databaseBlock" = "pageBlock",
): Promise<void> {
  if (!canEdit(editor)) return;
  const asked = blockAt(editor.state);
  const from = asked ? idOf(asked.node) : null;
  try {
    // First what puts the block there: without it there would be a page that nothing shows.
    const { putBeside } = await import("./subpageParts");
    const pageId = await make();
    if (pageId !== null) runAsStep(editor, "subpage", putBeside(from, pageId, as));
  } catch {
    showToast({
      title: as === "pageBlock" ? "The page could not be made" : "The database could not be made",
      tone: "danger",
    });
  }
}
