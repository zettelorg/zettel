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

/** A block as what it shows reaches it: the editor it is in, and where it is now. */
export type Reached = Pick<ShownProps, "editor" | "getPos">;

/** Chooses the block as a whole in the text. Enter leads from there into its source. */
function choose({ editor, getPos }: Reached): void {
  const pos = editor.isDestroyed ? undefined : getPos();
  if (pos === undefined) return;
  const { state, view } = editor;
  view.dispatch(state.tr.setSelection(blockSelection(state.doc, indexAt(state.doc, pos))));
}

/** Gives the keyboard back to the text, with the block chosen. */
export function backToText(part: Reached): void {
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
 * Shows a block as code again, or as the line that it is. The head goes with that, and its menu,
 * which would give the keyboard back to a button that is gone: it goes to the code, now and once
 * the menu has closed.
 */
export function showAsCode(
  { editor, onCode }: Pick<ShownProps, "editor" | "onCode">,
  change: () => void,
): void {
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

export interface HeadProps {
  icon: LucideIcon;
  /** What kind of block it is. It is always there: what stands below can look like anything. */
  label: string;
  /** What is said beside that, also to a screen reader, for as long as it holds. */
  status?: string;
  /** What stands between that and the menu. */
  tools?: ReactNode;
  /** The entries of the menu. */
  children: ReactNode;
}

/** What stands above what a block shows, whatever it shows: its kind, in words of ours, and its menu. */
export function Head({ icon, label, status, tools, children }: HeadProps) {
  return (
    <div className="blk-shown-head">
      <span className="mr-auto flex min-w-0 items-center gap-1.5 text-xs">
        <Icon icon={icon} size="sm" />
        <span className="shrink-0">{label}</span>
        <span role="status" className="truncate">
          {status}
        </span>
      </span>
      {tools}
      <Menu align="end" trigger={<IconButton icon={Ellipsis} label={`${label} actions`} />}>
        {children}
      </Menu>
    </div>
  );
}

interface ShownHeadProps extends Omit<HeadProps, "tools"> {
  part: ShownProps;
}

/** The head of code that is shown as what it makes: with the way to its source. */
export function ShownHead({ part, ...head }: ShownHeadProps) {
  const isOpen = useStore(part.isOpen);
  const tools = (
    <>
      {isOpen && (
        <CopyCode editor={part.editor} code={part.node.textContent} onSelect={part.onSelect} />
      )}
      <SourceButton {...part} />
    </>
  );
  return <Head {...head} tools={tools} />;
}
