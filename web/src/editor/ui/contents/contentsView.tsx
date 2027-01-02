import type { Editor } from "@tiptap/core";

import { type BlockPart, type Portals, ReactBlockView } from "../blocks/portals";
import type { MakeBlockView } from "../blocks/views";
import { Later } from "../Later";
import { type Lazy, lazily } from "../lazy";
import type { PageDirectory } from "../pages/directory";
import type * as Parts from "./Contents";

const LOST = "The headings of this page could not be loaded";

/** What lists the headings: a file of its own, which only a page with such a block asks for. */
export type LazyContents = Lazy<typeof Parts>;
export const sharedContents: LazyContents = lazily(() => import("./Contents"));

/** As high as the list will be, if each heading is one line: what is below it stays where it is. */
function roomFor({ state }: Editor): string {
  const headings = state.doc.children.filter(({ attrs }) => attrs["kind"] === "heading");
  return `${1.65625 * headings.length}rem`;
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
    const { editor } = props;
    const Part: BlockPart = () => (
      <Later lazy={sharedContents} lost={LOST} room={roomFor(editor)}>
        {({ Contents }) => <Contents editor={editor} pages={pages} />}
      </Later>
    );
    return new ContentsView(props, portals, Part);
  };
