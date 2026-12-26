import { type BlockPart, type Portals, ReactBlockView } from "../blocks/portals";
import type { BlockViewProps } from "../blocks/view";
import type { MakeBlockView } from "../blocks/views";
import { useStore } from "../store";
import { CONTROLS } from "./controls";
import type { FilesContext } from "./context";
import type { FileBlockKind } from "./kinds";
import type { LazyFiles } from "./lazy";
import type { FilePartProps } from "./pieces";
import { Unloaded } from "./room";

/**
 * The element of a block that holds a file. A click on the picture itself goes to the text, which
 * chooses the block; only the controls keep their clicks and keys. What follows the keyboard in
 * them is fetched with what draws them.
 */
class FileBlockView extends ReactBlockView {
  private readonly leave: () => void;

  constructor(props: BlockViewProps, portals: Portals, Part: BlockPart, lazy: LazyFiles) {
    super(props, portals, Part);
    const { editor, mount, getPos } = this;
    let stop = (): void => undefined;
    const forget = lazy.whenHere((parts) => {
      stop = parts.attend({ editor, mount, getPos });
    });
    this.leave = () => {
      forget();
      stop();
    };
    lazy.want();
  }

  override stopEvent(event: Event): boolean {
    const { target } = event;
    return target instanceof Element && target.closest(CONTROLS) !== null;
  }

  override destroy(): void {
    super.destroy();
    this.leave();
  }
}

interface ShownProps extends FilePartProps {
  lazy: LazyFiles;
  kind: FileBlockKind;
}

/**
 * The inside of such a block: its room until what draws pictures and files has come, and then the
 * picture or the file, in the same element. The text is not drawn again for that.
 */
function FilePart({ lazy, kind, ...part }: ShownProps) {
  const fetched = useStore(lazy.state);
  if (fetched.is === "here") {
    const Shown = kind === "image" ? fetched.parts.ImageBlock : fetched.parts.FileBlock;
    return <Shown {...part} />;
  }
  return (
    <Unloaded
      kind={kind}
      node={part.node}
      editor={part.editor}
      getPos={part.getPos}
      hasFiles={part.context.files !== null}
      coming={fetched.is}
      again={lazy.demand}
    />
  );
}

const viewOf =
  (context: FilesContext, portals: Portals, lazy: LazyFiles, kind: FileBlockKind) =>
  (props: BlockViewProps) => {
    const Part: BlockPart = (part) => (
      <FilePart {...part} editor={props.editor} context={context} lazy={lazy} kind={kind} />
    );
    return new FileBlockView(props, portals, Part, lazy);
  };

/** The elements of pictures and files, for the editor's list of block views. */
export const fileViews = (
  context: FilesContext,
  portals: Portals,
  lazy: LazyFiles,
): Record<FileBlockKind, MakeBlockView> => ({
  image: viewOf(context, portals, lazy, "image"),
  file: viewOf(context, portals, lazy, "file"),
});
