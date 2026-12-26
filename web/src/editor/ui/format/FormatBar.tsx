import type { Editor } from "@tiptap/core";
import {
  Baseline,
  Bold,
  ChevronDown,
  Code,
  Italic,
  Link,
  type LucideIcon,
  Strikethrough,
  Underline,
} from "lucide-react";
import { useCallback, useEffect, useRef, type KeyboardEvent } from "react";

import { Button, Icon, IconButton, Menu, MenuGroup, MenuItem, Tag, Tooltip } from "@/ui";

import { turnInto } from "../../flat/turnInto";
import { displayKind, displayLevel } from "../../schema/kinds";
import { floating, isTouch, useFloating, type Where } from "../floating";
import { TEXT_CHOICES } from "../slash/catalogue";
import { runAsStep } from "../steps";
import { useStore } from "../store";
import { useEditorValue } from "../useEditorValue";
import { colourName, COLOURS } from "./colours";
import {
  type ColourPart,
  coloursOf,
  paintText,
  SIMPLE_MARKS,
  type SimpleMark,
  toggleMark,
  withMod,
} from "./marks";
import { useCanEdit } from "../useCanEdit";
import { editLink, type FormatState, formattingOf } from "./range";

const ICONS: Record<SimpleMark, LucideIcon> = {
  bold: Bold,
  italic: Italic,
  underline: Underline,
  strike: Strikethrough,
  code: Code,
};

/** The name of the kind of the block the marked text begins in. */
function kindName(editor: Editor): string {
  const { parent } = editor.state.selection.$from;
  if (parent.type.spec.code) return "Code block";
  const kind = displayKind(parent.attrs["kind"]);
  const level = kind === "heading" ? displayLevel(parent.attrs["level"]) : null;
  const choice = TEXT_CHOICES.find(
    ({ make }) =>
      make.is === "text" &&
      make.target.kind === kind &&
      (make.target.kind !== "heading" || make.target.level === level),
  );
  return choice?.label ?? "Text";
}

function TurnInto({ editor }: { editor: Editor }) {
  return (
    <Menu
      trigger={
        <Button variant="ghost" size="sm" aria-label={`Turn into: ${kindName(editor)}`}>
          {kindName(editor)}
          <Icon icon={ChevronDown} size="sm" />
        </Button>
      }
    >
      {TEXT_CHOICES.map(({ id, label, icon, make }) => (
        <MenuItem
          key={id}
          icon={icon}
          onClick={() => {
            if (make.is === "text") runAsStep(editor, "turnInto", turnInto(make.target));
            editor.view.focus();
          }}
        >
          {label}
        </MenuItem>
      ))}
    </Menu>
  );
}

const PARTS: readonly { part: ColourPart; label: string }[] = [
  { part: "text", label: "Text colour" },
  { part: "background", label: "Background" },
];

function Colours({ editor }: { editor: Editor }) {
  const now = coloursOf(editor.state);
  return (
    <Menu trigger={<IconButton icon={Baseline} label="Colour" size="sm" />}>
      {PARTS.map(({ part, label }) => (
        <MenuGroup key={part} label={label}>
          <MenuItem onClick={() => paintText(editor, part, null)}>Default</MenuItem>
          {COLOURS.map((color) => (
            <MenuItem
              key={color}
              aria-current={now[part] === color || undefined}
              onClick={() => paintText(editor, part, color)}
            >
              <span className="flex items-center gap-2">
                <Tag color={color}>A</Tag>
                {colourName(color)}
              </span>
            </MenuItem>
          ))}
        </MenuGroup>
      ))}
    </Menu>
  );
}

/** Left and right go from button to button, as in any toolbar; Escape goes back to the text. */
function onBarKey(event: KeyboardEvent<HTMLDivElement>, editor: Editor): void {
  const buttons = [...event.currentTarget.querySelectorAll("button")];
  const at = buttons.findIndex((button) => button === document.activeElement);
  const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
  if (event.key === "Escape") editor.view.focus();
  else if (step !== undefined && at !== -1) {
    buttons[(at + step + buttons.length) % buttons.length]?.focus();
  } else return;
  event.preventDefault();
}

const markedText: Where = (state) => formattingOf(state).marked;

/**
 * The bar over marked text: what kind of block it is, the marks, a link and the colours. Each
 * button has a key of its own, and Alt and F10 put the focus in the bar. A page that may only be
 * read has none.
 */
export function FormatBar({ editor, state }: { editor: Editor; state: FormatState }) {
  const { marked } = useEditorValue(editor, formattingOf);
  const isMarking = useStore(state.isMarking);
  const editing = useStore(state.editing);
  const focusAsked = useStore(state.focusBar);
  const mayEdit = useCanEdit(editor);
  const bar = useRef<HTMLElement | null>(null);
  const float = useFloating(editor, markedText, isTouch() ? "below" : "above");
  const attach = useCallback(
    (element: HTMLElement | null) => {
      bar.current = element;
      const release = float(element);
      return () => {
        bar.current = null;
        release?.();
      };
    },
    [float],
  );
  useEffect(() => {
    if (focusAsked > 0) bar.current?.querySelector("button")?.focus();
  }, [focusAsked]);
  if (marked === null || isMarking || editing !== null || !mayEdit) return null;
  return (
    <div
      ref={attach}
      role="toolbar"
      aria-label="Formatting"
      tabIndex={-1}
      onMouseDown={(event) => event.preventDefault()}
      onKeyDown={(event) => onBarKey(event, editor)}
      className={`${floating} flex max-w-[calc(100vw-24px)] items-center gap-0.5 overflow-x-auto rounded-md border border-line bg-surface p-1 text-sm shadow-md`}
    >
      <TurnInto editor={editor} />
      <span aria-hidden="true" className="mx-0.5 h-4 w-px shrink-0 bg-line" />
      {SIMPLE_MARKS.map(({ name, label, keys }) => (
        <Tooltip key={name} content={label} shortcut={withMod(keys)} side="top">
          <IconButton
            icon={ICONS[name]}
            label={label}
            size="sm"
            pressed={editor.isActive(name)}
            onClick={() => toggleMark(editor, name)}
          />
        </Tooltip>
      ))}
      <Tooltip content="Link" shortcut={withMod("K")} side="top">
        <IconButton
          icon={Link}
          label="Link"
          size="sm"
          pressed={editor.isActive("link")}
          onClick={() => editLink(editor, state)}
        />
      </Tooltip>
      <Colours editor={editor} />
    </div>
  );
}
