// This file is fetched after the editor, whose modules it uses. Naming the editor here says so to
// the bundler: without it, what both use is cut out of the editor's file into a third one.
import "../../editor";

import type { Editor } from "@tiptap/core";
import { TextSelection } from "@tiptap/pm/state";
import { useEffect, useState } from "react";

import { parseId } from "@/api/boundary";
import { leadToTop } from "@/lib/focus";

import { focusText } from "../../focusText";
import { idOf, readBlocks } from "../../flat/model";
import { closedToggles, flipToggle } from "../../flat/outlinePlugin";
import { isTouch } from "../floating";
import { type PageDirectory, shownTitle } from "../pages/directory";
import { nameOf } from "../people/directory";
import { canEdit } from "../steps";
import { useEditorValue } from "../useEditorValue";
import { HeadingList } from "./HeadingList";
import { type Heading, headingReader, type LeafWords } from "./headings";

/**
 * Leads to a heading: the caret goes to its end, which opens whatever hides it, it opens itself, and the heading to the top of the window.
 * On a phone the keyboard would come up over it, so there the text does not get the focus.
 */
function leadTo(editor: Editor, { index }: Heading): void {
  const { state, view } = editor;
  const block = readBlocks(state.doc)[index];
  if (!block) return;
  view.dispatch(state.tr.setSelection(TextSelection.create(state.doc, block.end - 1)));
  const id = idOf(block.node);
  if (id !== null && closedToggles(view.state).has(id)) {
    flipToggle(index)(view.state, (tr) => view.dispatch(tr));
  }
  if (canEdit(editor) && !isTouch()) focusText(editor);
  const drawn = view.dom.children[index];
  if (drawn) leadToTop(drawn);
}

const wordsIn =
  (pages: PageDirectory | null): LeafWords =>
  ({ type, attrs }) => {
    if (type.name === "mention") return `@${nameOf(attrs["userId"], pages?.people)}`;
    if (type.name !== "pageLink") return " ";
    const page = parseId("PageId", String(attrs["pageId"]));
    return shownTitle(page === null ? null : (pages?.find(page) ?? null));
  };

interface ContentsProps {
  editor: Editor;
  pages: PageDirectory | null;
}

/** The list of the headings, which follows them while somebody writes. */
export function Contents({ editor, pages }: ContentsProps) {
  const [read, setRead] = useState(() => headingReader(wordsIn(pages)));
  // A page that is linked in a heading can get another title, and a person another name, and the text stays what it was.
  useEffect(() => {
    const again = () => setRead(() => headingReader(wordsIn(pages)));
    const stops = [pages?.subscribe(again), pages?.people?.subscribe(again)];
    return () => stops.forEach((stop) => stop?.());
  }, [pages]);
  const headings = useEditorValue(editor, read);
  return <HeadingList headings={headings} onLead={(heading) => leadTo(editor, heading)} />;
}
