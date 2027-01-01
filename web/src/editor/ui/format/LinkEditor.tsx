import type { Editor } from "@tiptap/core";
import { ExternalLink, Pencil, Unlink } from "lucide-react";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type SyntheticEvent,
} from "react";

import { Button, IconButton, TextField, Tooltip } from "@/ui";

import { focusStill } from "@/lib/focus";
import { floating, useFloating, type Where } from "../floating";
import { rangeOf } from "../kept";
import type { LinkShows } from "../shown/link/links";
import { ShowLinkAs } from "../shown/link/ShowLinkAs";
import { asAddress } from "../paste/address";
import { useStore } from "../store";
import { useEditorValue } from "../useEditorValue";
import { applyLink, backToText, linkKept, withMod } from "./marks";
import { useCanEdit } from "../useCanEdit";
import {
  editLink,
  follow,
  type FormatState,
  formattingOf,
  type LinkAt,
  type LinkEdit,
} from "./range";

const surface = `${floating} rounded-md border border-line bg-surface text-sm text-ink shadow-md`;

const REFUSED = "A link cannot lead there. Use an address that starts with https://.";
const GONE = "The text for this link is gone.";

interface FieldProps {
  editor: Editor;
  link: LinkEdit;
  onClose: () => void;
}

/**
 * The address of a link, typed. Only an address a link may lead to is taken, and it is put on the
 * text where that is when Apply is pressed: others may have written around it meanwhile. The field
 * never goes by itself while somebody types in it. When its text is gone it says so, and waits to be
 * closed.
 */
function LinkField({ editor, link, onClose }: FieldProps) {
  const [typed, setTyped] = useState(link.typed ?? link.href ?? "");
  const [isRefused, setRefused] = useState(false);
  const isGone = useEditorValue(editor, (state) => rangeOf(state, link.kept) === null);
  // Without its text the field stays with the caret, which is where that text was.
  const where = useCallback<Where>(
    (state) => rangeOf(state, link.kept) ?? { from: state.selection.from, to: state.selection.to },
    [link],
  );
  const place = useFloating(editor, where);
  const close = () => {
    onClose();
    backToText(editor, rangeOf(editor.state, link.kept));
  };
  /** Escape closes the field from wherever the focus is in it. */
  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    if (event.key === "Escape") close();
  };
  const field = useRef<HTMLInputElement>(null);
  // The field is why the editor opened: typing goes on in it at once.
  useEffect(() => focusStill(field.current), []);
  // Whatever else closes the field, the focus that was in it goes back to the text, and is not lost.
  // Nobody chose that moment, so nothing is left marked for the next letter to replace.
  useLayoutEffect(() => {
    const form = field.current?.form;
    return () => {
      if (form?.contains(document.activeElement) && !editor.isDestroyed) backToText(editor, null);
    };
  }, [editor]);
  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    const address = asAddress(typed, "typed");
    if (address === null && typed.trim() !== "") {
      setRefused(true);
      return;
    }
    if (linkKept(editor, link.kept, address)) onClose();
  };
  return (
    <div
      ref={place}
      role="dialog"
      aria-label="Link"
      className={`${surface} w-[min(22rem,calc(100vw-24px))] p-2`}
    >
      <form onSubmit={submit} className="flex flex-col gap-2">
        <div className="flex items-end gap-2">
          <TextField
            ref={field}
            label="Address"
            placeholder="https://"
            value={typed}
            onKeyDown={onKeyDown}
            error={isRefused ? REFUSED : undefined}
            onChange={(event) => {
              setTyped(event.target.value);
              setRefused(false);
            }}
            className="min-w-0 flex-1"
          />
          {/* Still a stop for the Tab key when it cannot be pressed: the focus may be on it. */}
          <Button
            type="submit"
            variant="primary"
            disabled={isGone}
            focusableWhenDisabled
            onKeyDown={onKeyDown}
          >
            {typed.trim() === "" && link.href !== "" ? "Remove" : "Apply"}
          </Button>
        </div>
        <div className={isGone ? "flex items-center justify-between gap-2" : "sr-only"}>
          <p role="status" className="text-xs text-ink-muted">
            {isGone ? GONE : ""}
          </p>
          {isGone && (
            <Button variant="ghost" size="sm" onClick={close} onKeyDown={onKeyDown}>
              Cancel
            </Button>
          )}
        </div>
      </form>
    </div>
  );
}

/** A link shortened to what tells it apart: where it leads, without the scheme. */
const shortened = (href: string): string => href.replace(/^https?:\/\//, "").replace(/\/$/, "");

interface BubbleProps {
  editor: Editor;
  link: LinkAt;
  /** `null` on a page that may only be read: its links are opened, and nothing else. */
  onEdit: (() => void) | null;
  /** What is known of where links lead, for a page that shows them as more than links. */
  links: LinkShows | null;
}

const linkWithCaret: Where = (state) => formattingOf(state).link;

/** Takes the link with the caret away, wherever its text is by now. */
function unlink(editor: Editor): void {
  const link = formattingOf(editor.state).link;
  if (link) applyLink(editor, link, null);
}

/** What stands under a link while the caret is in it: where it leads, and what to do with it. */
function LinkBubble({ editor, link, onEdit, links }: BubbleProps) {
  const place = useFloating(editor, linkWithCaret);
  return (
    <div
      ref={place}
      role="toolbar"
      aria-label="Link"
      tabIndex={-1}
      onMouseDown={(event) => event.preventDefault()}
      className={`${surface} flex max-w-[min(24rem,calc(100vw-24px))] items-center gap-0.5 py-1 pr-1 pl-2.5`}
    >
      <span className="min-w-0 flex-1 truncate text-ink-muted">
        {link.href === null ? "This address is not allowed" : shortened(link.href)}
      </span>
      {link.href !== null && (
        <Tooltip content="Open in a new tab" shortcut={withMod("click")} side="bottom">
          <IconButton
            icon={ExternalLink}
            label="Open link"
            size="sm"
            onClick={() => follow(link.href)}
          />
        </Tooltip>
      )}
      {onEdit && links && <ShowLinkAs editor={editor} links={links} />}
      {onEdit && (
        <>
          <Tooltip content="Edit" shortcut={withMod("K")} side="bottom">
            <IconButton icon={Pencil} label="Edit link" size="sm" onClick={onEdit} />
          </Tooltip>
          <Tooltip content="Remove link" side="bottom">
            <IconButton
              icon={Unlink}
              label="Remove link"
              size="sm"
              onClick={() => unlink(editor)}
            />
          </Tooltip>
        </>
      )}
    </div>
  );
}

interface LinkEditorProps {
  editor: Editor;
  state: FormatState;
  links?: LinkShows | null;
}

/**
 * Links: a small bar under the link with the caret, and a field for its address. Both belong to
 * this editor; no browser dialog and no library's popup is used. A page that may only be read has
 * no field, and its bar only opens the link.
 */
export function LinkEditor({ editor, state, links = null }: LinkEditorProps) {
  const editing = useStore(state.editing);
  const { link } = useEditorValue(editor, formattingOf);
  const isFocused = useEditorValue(editor, () => editor.isFocused);
  const mayEdit = useCanEdit(editor);
  if (editing && mayEdit) {
    return <LinkField editor={editor} link={editing} onClose={() => state.editing.set(null)} />;
  }
  if (!link || !isFocused) return null;
  const onEdit = mayEdit ? () => void editLink(editor, state) : null;
  return <LinkBubble editor={editor} link={link} onEdit={onEdit} links={links} />;
}
