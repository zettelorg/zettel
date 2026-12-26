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
import { useEffect, useLayoutEffect, useRef, type KeyboardEvent } from "react";

import type { BlockColor } from "@/api/types";
import { Button, Icon, IconButton, Menu, MenuGroup, MenuItem, Tag, tagColors, Tooltip } from "@/ui";

import { turnInto } from "../../flat/turnInto";
import { displayKind, displayLevel } from "../../schema/kinds";
import { boxOf, floatAt, floating, isTouch } from "../floating";
import { TEXT_CHOICES } from "../slash/catalogue";
import { runAsStep } from "../steps";
import { useStore } from "../store";
import { useEditorValue } from "../useEditorValue";
import {
  type ColourPart,
  coloursOf,
  paintText,
  SIMPLE_MARKS,
  type SimpleMark,
  toggleMark,
} from "./marks";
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
            if (make.is === "text") runAsStep(editor, turnInto(make.target));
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

const named = (color: BlockColor): string => color.charAt(0).toUpperCase() + color.slice(1);

function Colours({ editor }: { editor: Editor }) {
  const now = coloursOf(editor);
  return (
    <Menu trigger={<IconButton icon={Baseline} label="Colour" size="sm" />}>
      {PARTS.map(({ part, label }) => (
        <MenuGroup key={part} label={label}>
          <MenuItem onClick={() => paintText(editor, part, null)}>Default</MenuItem>
          {tagColors.map((color) => (
            <MenuItem
              key={color}
              aria-current={now[part] === color || undefined}
              onClick={() => paintText(editor, part, color)}
            >
              <span className="flex items-center gap-2">
                <Tag color={color}>A</Tag>
                {named(color)}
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

/**
 * The bar over marked text: what kind of block it is, the marks, a link and the colours. Each
 * button has a key of its own, and Alt and F10 put the focus in the bar.
 */
export function FormatBar({ editor, state }: { editor: Editor; state: FormatState }) {
  const { marked } = useEditorValue(editor, formattingOf);
  const isMarking = useStore(state.isMarking);
  const editing = useStore(state.editing);
  const focusAsked = useStore(state.focusBar);
  const bar = useRef<HTMLDivElement>(null);
  const isShown = marked !== null && !isMarking && editing === null;
  useLayoutEffect(() => {
    if (!isShown || !bar.current) return;
    floatAt(bar.current, boxOf(editor, marked.from, marked.to), isTouch() ? "below" : "above");
  }, [editor, isShown, marked]);
  useEffect(() => {
    if (focusAsked > 0) bar.current?.querySelector("button")?.focus();
  }, [focusAsked]);
  if (!isShown) return null;
  return (
    <div
      ref={bar}
      role="toolbar"
      aria-label="Formatting"
      tabIndex={-1}
      onMouseDown={(event) => event.preventDefault()}
      onKeyDown={(event) => onBarKey(event, editor)}
      className={`${floating} flex max-w-[calc(100vw-24px)] items-center gap-0.5 overflow-x-auto rounded-md border border-line bg-surface p-1 text-sm shadow-md`}
    >
      <TurnInto editor={editor} />
      <span aria-hidden="true" className="mx-0.5 h-4 w-px shrink-0 bg-line" />
      {SIMPLE_MARKS.map(({ name, label, shortcut }) => (
        <Tooltip key={name} content={label} shortcut={shortcut} side="top">
          <IconButton
            icon={ICONS[name]}
            label={label}
            size="sm"
            pressed={editor.isActive(name)}
            onClick={() => toggleMark(editor, name)}
          />
        </Tooltip>
      ))}
      <Tooltip content="Link" shortcut="Ctrl K" side="top">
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
