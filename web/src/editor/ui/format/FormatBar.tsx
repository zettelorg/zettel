import type { Editor } from "@tiptap/core";
import {
  Baseline,
  Bold,
  ChevronDown,
  Code,
  Italic,
  Link,
  type LucideIcon,
  MessageSquarePlus,
  Sigma,
  Sparkles,
  Strikethrough,
  Underline,
} from "lucide-react";
import { useCallback, useEffect, useRef, useSyncExternalStore, type KeyboardEvent } from "react";

import { Button, Icon, IconButton, Menu, MenuGroup, MenuItem, Tag, Tooltip } from "@/ui";

import { focusStill } from "@/lib/focus";
import { focusText } from "../../focusText";
import { turnInto } from "../../flat/turnInto";
import { displayKind, displayLevel } from "../../schema/kinds";
import { commentsOf } from "../comments/beside";
import type { TextComments } from "../comments/talk";
import { writeOnWords } from "../comments/words";
import { floating, isTouch, useFloating } from "../floating";
import { type HelpDesk, helpWithMarked } from "../help/desk";
import { TEXT_CHOICES } from "../slash/catalogue";
import { BLOCK_LOOKS } from "../slash/looks";
import { runAsStep } from "../steps";
import type { Range } from "../kept";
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
import { useMarkedMay } from "./may";
import { editLink, type FormatState, formattingOf, markedText } from "./range";

const ICONS: Record<SimpleMark, LucideIcon> = {
  bold: Bold,
  italic: Italic,
  underline: Underline,
  strike: Strikethrough,
  code: Code,
  math: Sigma,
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
      {TEXT_CHOICES.map(({ id, label, look, make }) => (
        <MenuItem
          key={id}
          icon={BLOCK_LOOKS[look].icon}
          onClick={() => {
            if (make.is === "text") runAsStep(editor, "turnInto", turnInto(make.target));
            focusText(editor);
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
  if (event.key === "Escape") focusText(editor);
  else if (step !== undefined && at !== -1) {
    focusStill(buttons[(at + step + buttons.length) % buttons.length]);
  } else return;
  event.preventDefault();
}

const divider = <span aria-hidden="true" className="mx-0.5 h-4 w-px shrink-0 bg-line" />;

/** What the text can look like: for whoever may change the page. */
function Looks({ editor, state }: Pick<FormatBarProps, "editor" | "state">) {
  return (
    <>
      <TurnInto editor={editor} />
      {divider}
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
    </>
  );
}

function CommentButton({ editor, comments }: { editor: Editor; comments: TextComments }) {
  return (
    <Tooltip content="Comment" shortcut={withMod("Alt M")} side="top">
      <Button
        variant="ghost"
        size="sm"
        iconStart={<Icon icon={MessageSquarePlus} size="sm" />}
        onClick={() => writeOnWords(editor, comments)}
      >
        Comment
      </Button>
    </Tooltip>
  );
}

/** Opens the card with help beside the marked text. Without a language model there is no such button. */
function HelpButton({ editor, desk }: { editor: Editor; desk: HelpDesk }) {
  const { help } = desk;
  const standing = useSyncExternalStore(help.subscribe, help.standing);
  useEffect(() => help.want(), [help]);
  if (standing.is === "off") return null;
  return (
    <>
      <Button
        variant="ghost"
        size="sm"
        iconStart={<Icon icon={Sparkles} size="sm" />}
        onClick={() => helpWithMarked(editor, desk)}
      >
        Help
      </Button>
      {divider}
    </>
  );
}

const nothing = () => () => undefined;

/**
 * Whether the card with help is in place of the bar: while the person is in it, and until they mark something else. Then
 * they can ask for help with that, or give it another look.
 */
function useIsHelping(editor: Editor, desk: HelpDesk | null, marked: Range | null): boolean {
  const press = useSyncExternalStore(
    desk?.open.subscribe ?? nothing,
    () => desk?.open.get() ?? null,
  );
  if (press === null) return false;
  const { place } = press;
  const isSame =
    place.is === "marked" && place.range.from === marked?.from && place.range.to === marked.to;
  return isSame || !editor.isFocused;
}

export interface FormatBarProps {
  editor: Editor;
  state: FormatState;
  /** Help with the text, where somebody helps. */
  desk?: HelpDesk | null;
}

/**
 * The bar over marked text: what kind of block it is, the marks, a link and the colours, and a
 * comment on it. Each button has a key of its own, and Alt and F10 put the focus in the bar. Who
 * may comment on the page and not change it gets that button alone, and who may only read no bar.
 */
export function FormatBar({ editor, state, desk = null }: FormatBarProps) {
  const { marked } = useEditorValue(editor, formattingOf);
  const isHelping = useIsHelping(editor, desk, marked);
  const isMarking = useStore(state.isMarking);
  const editing = useStore(state.editing);
  const focusAsked = useStore(state.focusBar);
  const may = useMarkedMay(editor);
  const comments = commentsOf(editor);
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
    if (focusAsked > 0) focusStill(bar.current?.querySelector("button"));
  }, [focusAsked]);
  if (marked === null || isHelping || isMarking || editing !== null || may === "nothing")
    return null;
  return (
    <div
      ref={attach}
      role="toolbar"
      aria-label={may === "comment" ? "Marked text" : "Formatting"}
      tabIndex={-1}
      onMouseDown={(event) => event.preventDefault()}
      onKeyDown={(event) => onBarKey(event, editor)}
      className={`${floating} flex max-w-[calc(100vw-24px)] items-center gap-0.5 overflow-x-auto rounded-md border border-line bg-surface p-1 text-sm shadow-md`}
    >
      {may !== "comment" && desk !== null && <HelpButton editor={editor} desk={desk} />}
      {may !== "comment" && <Looks editor={editor} state={state} />}
      {may === "all" && divider}
      {may !== "edit" && comments !== null && <CommentButton editor={editor} comments={comments} />}
    </div>
  );
}
