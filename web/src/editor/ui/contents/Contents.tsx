import type { Editor } from "@tiptap/core";
import { TextSelection } from "@tiptap/pm/state";
import { useState } from "react";

import { leadToTop } from "@/lib/focus";
import { HeadingList } from "@/ui/shown/contents/HeadingList";

import { focusText } from "../../focusText";
import type { BlockPart, Portals } from "../blocks/portals";
import { ReactBlockView } from "../blocks/portals";
import type { MakeBlockView } from "../blocks/views";
import { isTouch } from "../floating";
import { type PageDirectory, shownTitle } from "../pages/directory";
import { canEdit } from "../steps";
import { useEditorValue } from "../useEditorValue";
import { type Heading, headingReader, type LeafWords } from "./headings";
import { parseId } from "@/api/boundary";

/**
 * Leads to a heading: the caret goes to its end, which opens whatever hides it, and the heading to the top of the window.
 * On a phone the keyboard would come up over it, so there the text does not get the focus.
 */
function leadTo(editor: Editor, { index }: Heading): void {
  const { state, view } = editor;
  let at: number | null = null;
  state.doc.forEach((node, pos, place) => {
    if (place === index) at = pos + node.nodeSize - 1;
  });
  if (at === null) return;
  view.dispatch(state.tr.setSelection(TextSelection.create(state.doc, at)));
  if (canEdit(editor) && !isTouch()) focusText(editor);
  const drawn = view.dom.children[index];
  if (drawn) leadToTop(drawn);
}

const wordsIn =
  (pages: PageDirectory | null): LeafWords =>
  ({ type, attrs }) => {
    const id: unknown = attrs["pageId"];
    if (type.name !== "pageLink" || typeof id !== "string") return " ";
    const page = parseId("PageId", id);
    return shownTitle(page === null ? null : (pages?.find(page) ?? null));
  };

function Contents({ editor, pages }: { editor: Editor; pages: PageDirectory | null }) {
  const [read] = useState(() => headingReader(wordsIn(pages)));
  const headings = useEditorValue(editor, read);
  return <HeadingList headings={headings} onLead={(heading) => leadTo(editor, heading)} />;
}

/** The list of the headings. What it says is pressed there; anywhere else a press chooses the block. */
class ContentsView extends ReactBlockView {
  override stopEvent({ target }: Event): boolean {
    return target instanceof Element && target.closest("button") !== null;
  }
}

/** The element of a block that lists the headings of its page, and follows them while somebody writes. */
export const contentsView =
  (portals: Portals, pages: PageDirectory | null): MakeBlockView =>
  (props) => {
    const Part: BlockPart = () => <Contents editor={props.editor} pages={pages} />;
    return new ContentsView(props, portals, Part);
  };
