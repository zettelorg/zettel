import type { ReactNode } from "react";

import { type BlockPart, type Portals, ReactBlockView } from "../blocks/portals";
import type { BlockViewProps } from "../blocks/view";
import type { MakeBlockView } from "../blocks/views";
import type { FilesContext } from "./context";
import { FileBlock } from "./FileBlock";
import { ImageBlock } from "./ImageBlock";
import { keepKeyboard } from "./keyboard";
import { backToText, CONTROLS, type FilePartProps } from "./pieces";

import "./files.css";

/**
 * The element of a block that holds a file. A click on the picture itself goes to the text, which
 * chooses the block; only the controls keep their clicks and keys.
 */
class FileBlockView extends ReactBlockView {
  private readonly stopKeeping = keepKeyboard(this.mount, (byPointer) => this.handOn(byPointer));

  override stopEvent(event: Event): boolean {
    const { target } = event;
    return target instanceof Element && target.closest(CONTROLS) !== null;
  }

  /**
   * The control that had the keyboard is gone. Whoever worked it by the keyboard goes on with the
   * button that stands in the block now, or with the block itself, chosen in the text; whoever
   * pressed it with the mouse goes on writing. A block that is gone leaves the keyboard to the text.
   */
  private handOn(byPointer: boolean): void {
    const { editor, mount, getPos } = this;
    if (editor.isDestroyed) return;
    const stays = mount.isConnected && !byPointer;
    const next = stays ? mount.querySelector<HTMLElement>("button:not(:disabled)") : null;
    if (next) next.focus();
    else if (stays) backToText({ editor, getPos });
    else editor.view.focus();
  }

  override destroy(): void {
    super.destroy();
    this.stopKeeping();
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
