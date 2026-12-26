import type { Editor } from "@tiptap/core";
import { ExternalLink, Pencil, Unlink } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState, type SyntheticEvent } from "react";

import { Button, IconButton, TextField, Tooltip } from "@/ui";

import { boxOf, floatAt, floating } from "../floating";
import { asAddress } from "../paste/address";
import { useStore } from "../store";
import { useEditorValue } from "../useEditorValue";
import { applyLink } from "./marks";
import { follow, type FormatState, formattingOf, type LinkAt } from "./range";

const surface = `${floating} rounded-md border border-line bg-surface text-sm text-ink shadow-md`;

/** Puts the element under the text of the range, before the browser paints it. */
function usePlace(editor: Editor, range: LinkAt | null) {
  const element = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (range && element.current) floatAt(element.current, boxOf(editor, range.from, range.to));
  }, [editor, range]);
  return element;
}

interface FieldProps {
  editor: Editor;
  link: LinkAt;
  onClose: () => void;
}

/** The address of a link, typed. Only an address a link may lead to is taken. */
function LinkField({ editor, link, onClose }: FieldProps) {
  const [typed, setTyped] = useState(link.href ?? "");
  const [isRefused, setRefused] = useState(false);
  const place = usePlace(editor, link);
  const close = () => {
    onClose();
    editor.view.focus();
  };
  const field = useRef<HTMLInputElement>(null);
  // The field is why the editor opened: typing goes on in it at once.
  useEffect(() => field.current?.focus(), []);
  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    const address = asAddress(typed, "typed");
    if (address === null && typed.trim() !== "") {
      setRefused(true);
      return;
    }
    onClose();
    applyLink(editor, link, address);
  };
  return (
    <div
      ref={place}
      role="dialog"
      aria-label="Link"
      className={`${surface} w-[min(22rem,calc(100vw-24px))] p-2`}
    >
      <form onSubmit={submit} className="flex items-end gap-2">
        <TextField
          ref={field}
          label="Address"
          placeholder="https://"
          value={typed}
          onKeyDown={(event) => {
            if (event.key === "Escape") close();
          }}
          error={
            isRefused
              ? "A link cannot lead there. Use an address that starts with https://."
              : undefined
          }
          onChange={(event) => {
            setTyped(event.target.value);
            setRefused(false);
          }}
          className="min-w-0 flex-1"
        />
        <Button type="submit" variant="primary">
          {typed.trim() === "" && link.href !== "" ? "Remove" : "Apply"}
        </Button>
      </form>
    </div>
  );
}

/** A link shortened to what tells it apart: where it leads, without the scheme. */
const shortened = (href: string): string => href.replace(/^https?:\/\//, "").replace(/\/$/, "");

interface BubbleProps {
  editor: Editor;
  link: LinkAt;
  onEdit: () => void;
}

/** What stands under a link while the caret is in it: where it leads, and what to do with it. */
function LinkBubble({ editor, link, onEdit }: BubbleProps) {
  const place = usePlace(editor, link);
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
        <Tooltip content="Open in a new tab" shortcut="Ctrl click" side="bottom">
          <IconButton
            icon={ExternalLink}
            label="Open link"
            size="sm"
            onClick={() => follow(link.href)}
          />
        </Tooltip>
      )}
      <Tooltip content="Edit" shortcut="Ctrl K" side="bottom">
        <IconButton icon={Pencil} label="Edit link" size="sm" onClick={onEdit} />
      </Tooltip>
      <Tooltip content="Remove link" side="bottom">
        <IconButton
          icon={Unlink}
          label="Remove link"
          size="sm"
          onClick={() => applyLink(editor, link, null)}
        />
      </Tooltip>
    </div>
  );
}

/**
 * Links: a small bar under the link with the caret, and a field for its address. Both belong to
 * this editor; no browser dialog and no library's popup is used.
 */
export function LinkEditor({ editor, state }: { editor: Editor; state: FormatState }) {
  const editing = useStore(state.editing);
  const { link } = useEditorValue(editor, formattingOf);
  const isFocused = useEditorValue(editor, () => editor.isFocused);
  if (editing) {
    return (
      <LinkField
        key={`${editing.from}-${editing.to}`}
        editor={editor}
        link={editing}
        onClose={() => state.editing.set(null)}
      />
    );
  }
  if (!link || !isFocused) return null;
  return <LinkBubble editor={editor} link={link} onEdit={() => state.editing.set(link)} />;
}
