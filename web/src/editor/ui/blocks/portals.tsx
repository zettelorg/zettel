import type { Node } from "@tiptap/pm/model";
import type { ReactNode } from "react";
import { createPortal } from "react-dom";

import type { StepName } from "../steps";
import { createStore, type Store, useStore } from "../store";
import { BlockView, type BlockViewProps } from "./view";

/** What a block drawn by React is given: the node as it is now, and a way to change its attributes. */
export interface BlockPartProps {
  node: Node;
  /** Changes one attribute of the block, which never touches anybody's text. */
  setAttribute: (step: StepName, name: string, value: unknown) => void;
  /** Where the block is now, or `undefined` once it is gone. */
  getPos: () => number | undefined;
}

export type BlockPart = (props: BlockPartProps) => ReactNode;

interface Portal {
  key: number;
  element: HTMLElement;
  Part: BlockPart;
  props: Store<BlockPartProps>;
}

/** The blocks of one editor that React draws. They are drawn in the editor's one React root. */
export interface Portals {
  list: Store<readonly Portal[]>;
  next: number;
}

export const createPortals = (): Portals => ({ list: createStore<readonly Portal[]>([]), next: 0 });

function Bound({ Part, props }: Pick<Portal, "Part" | "props">) {
  return <Part {...useStore(props)} />;
}

/** Draws every such block into its own element in the text. */
export function BlockPortals({ portals }: { portals: Portals }) {
  return useStore(portals.list).map(({ key, element, Part, props }) =>
    createPortal(<Bound Part={Part} props={props} />, element, String(key)),
  );
}

/** A place in a block where React draws, for as long as it is there. */
export interface Mounted {
  /** Not text: ProseMirror leaves it alone, and so does the caret. */
  element: HTMLElement;
  /** Draws it again, with the block as it is now. */
  set: (props: BlockPartProps) => void;
  remove: () => void;
}

/** Makes such a place. Whoever asks puts its element into the block. */
export function mountPart(portals: Portals, Part: BlockPart, props: BlockPartProps): Mounted {
  const element = document.createElement("div");
  element.className = "blk-part";
  element.contentEditable = "false";
  element.dataset["blockControl"] = "";
  const portal: Portal = { key: portals.next++, element, Part, props: createStore(props) };
  portals.list.set([...portals.list.get(), portal]);
  return {
    element,
    set: (next) => portal.props.set(next),
    remove: () => {
      portals.list.set(portals.list.get().filter((one) => one !== portal));
      element.remove();
    },
  };
}

/**
 * A block whose inside is drawn by React: a picture with its progress, a file, the head of a code
 * block. The element of the block stays plain DOM; `mount` is where React draws.
 */
export class ReactBlockView extends BlockView {
  protected readonly mount: HTMLElement;
  private readonly part: Mounted;

  constructor(props: BlockViewProps, portals: Portals, Part: BlockPart) {
    super(props);
    this.part = mountPart(portals, Part, this.partProps());
    this.mount = this.part.element;
    this.dom.append(this.mount);
  }

  private partProps(): BlockPartProps {
    return {
      node: this.node,
      setAttribute: (step, name, value) => this.setAttribute(step, name, value),
      getPos: this.getPos,
    };
  }

  protected override changed(_before: Node): void {
    this.part.set(this.partProps());
  }

  destroy(): void {
    this.part.remove();
  }
}
