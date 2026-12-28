import { type LucideIcon, Ellipsis } from "lucide-react";
import type { ReactNode } from "react";

import { Button, Icon, IconButton, Menu } from "@/ui";

import { indexAt } from "../../flat/model";
import { CopyCode } from "../code/CopyCode";
import { blockSelection } from "../select/blockSelection";
import { useStore } from "../store";
import { useCanEdit } from "../useCanEdit";
import type { ShownProps } from "./Shown";
import { isCaretIn } from "./source";

/** Chooses the block as a whole in the text. Enter leads from there into its source. */
function choose({ editor, getPos }: ShownProps): void {
  const pos = editor.isDestroyed ? undefined : getPos();
  if (pos === undefined) return;
  const { state, view } = editor;
  view.dispatch(state.tr.setSelection(blockSelection(state.doc, indexAt(state.doc, pos))));
}

/** Gives the keyboard back to the text, with the block chosen. */
export function backToText(part: ShownProps): void {
  if (part.editor.isDestroyed) return;
  choose(part);
  part.editor.view.focus();
}

/** Closes the source. A caret in it goes to the block as a whole. */
function close(part: ShownProps): void {
  part.isOpen.set(false);
  if (isCaretIn(part.editor, part.getPos())) choose(part);
}

/**
 * Shows a block as code again. The head goes with that, and its menu, which would give the keyboard
 * back to a button that is gone: it goes to the code, now and once the menu has closed.
 */
export function showAsCode({ editor, onCode }: ShownProps, change: () => void): void {
  change();
  onCode();
  requestAnimationFrame(() => {
    if (!editor.isDestroyed) onCode();
  });
}

/** The button that opens the source below, and closes it again. */
function SourceButton(part: ShownProps) {
  const mayEdit = useCanEdit(part.editor);
  const isOpen = useStore(part.isOpen);
  const open = () => {
    part.isOpen.set(true);
    if (mayEdit) part.onCode();
  };
  const name = mayEdit ? "Edit source" : "Show source";
  return (
    <Button
      size="sm"
      variant="ghost"
      aria-expanded={isOpen}
      onClick={() => (isOpen ? close(part) : open())}
    >
      {isOpen ? "Hide source" : name}
    </Button>
  );
}

interface ShownHeadProps {
  part: ShownProps;
  icon: LucideIcon;
  /** What kind of block it is. It is always there: what stands below can look like anything. */
  label: string;
  /** What is said beside that, also to a screen reader, for as long as it holds. */
  status?: string;
  children: ReactNode;
}

/** What stands above what a block shows. */
export function ShownHead({ part, icon, label, status, children }: ShownHeadProps) {
  const isOpen = useStore(part.isOpen);
  return (
    <div className="blk-shown-head">
      <span className="mr-auto flex min-w-0 items-center gap-1.5 text-xs">
        <Icon icon={icon} size="sm" />
        <span className="shrink-0">{label}</span>
        <span role="status" className="truncate">
          {status}
        </span>
      </span>
      {isOpen && (
        <CopyCode editor={part.editor} code={part.node.textContent} onSelect={part.onSelect} />
      )}
      <SourceButton {...part} />
      <Menu align="end" trigger={<IconButton icon={Ellipsis} label={`${label} actions`} />}>
        {children}
      </Menu>
    </div>
  );
}
