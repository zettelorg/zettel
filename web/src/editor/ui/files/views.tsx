import type { ReactNode } from "react";

import { type BlockPart, type Portals, ReactBlockView } from "../blocks/portals";
import type { BlockViewProps } from "../blocks/view";
import type { MakeBlockView } from "../blocks/views";
import type { FilesContext } from "./context";
import { FileBlock } from "./FileBlock";
import { ImageBlock } from "./ImageBlock";
import type { FilePartProps } from "./pieces";

import "./files.css";

/** What in such a block is worked by itself: a button, a field, a link, the handle for the width. */
const OWN = 'button, input, a, [role="slider"]';

/**
 * The element of a block that holds a file. A click on the picture itself goes to the text, which
 * chooses the block; only the controls keep their clicks and keys.
 */
class FileBlockView extends ReactBlockView {
  override stopEvent(event: Event): boolean {
    const { target } = event;
    return target instanceof Element && target.closest(OWN) !== null;
  }
}

const viewOf =
  (context: FilesContext, portals: Portals, Shown: (props: FilePartProps) => ReactNode) =>
  (props: BlockViewProps) => {
    const Part: BlockPart = (part) => <Shown {...part} editor={props.editor} context={context} />;
    return new FileBlockView(props, portals, Part);
  };

/** The elements of pictures and files, for the editor's list of block views. */
export const fileViews = (
  context: FilesContext,
  portals: Portals,
): Record<string, MakeBlockView> => ({
  image: viewOf(context, portals, ImageBlock),
  file: viewOf(context, portals, FileBlock),
});
