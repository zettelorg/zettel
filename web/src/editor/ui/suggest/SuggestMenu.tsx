import type { Editor } from "@tiptap/core";
import { useLayoutEffect, useRef, useState, type CSSProperties } from "react";

import { cx, Icon, Kbd } from "@/ui";

import { useEditorValue } from "../useEditorValue";
import { type Entry, MENU_ID, openMenu, optionId, pick, pointAt, type Source } from "./suggest";

const GAP = 6;
const EDGE = 12;

/**
 * Below the place the sign was typed at, above it where there is no room, and never outside the
 * window: on a phone the menu is nearly as wide as the screen.
 */
function place(editor: Editor, from: number, menu: HTMLElement): CSSProperties {
  const caret = editor.view.coordsAtPos(from);
  const { width, height } = menu.getBoundingClientRect();
  const fitsBelow = caret.bottom + GAP + height + EDGE <= window.innerHeight;
  const top = fitsBelow ? caret.bottom + GAP : Math.max(EDGE, caret.top - GAP - height);
  const left = Math.max(EDGE, Math.min(caret.left, window.innerWidth - width - EDGE));
  return { top, left };
}

function Glyph({ icon }: { icon: Entry["icon"] }) {
  return (
    <span className="grid size-[30px] shrink-0 place-items-center rounded-sm border border-line bg-canvas text-ink-muted">
      {typeof icon === "string" ? <span aria-hidden="true">{icon}</span> : <Icon icon={icon} />}
    </span>
  );
}

interface OptionProps {
  entry: Entry;
  index: number;
  isActive: boolean;
  onPoint: (index: number) => void;
  onPick: (index: number) => void;
}

function Option({ entry, index, isActive, onPoint, onPick }: OptionProps) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (isActive) ref.current?.scrollIntoView({ block: "nearest" });
  }, [isActive]);
  return (
    <div
      ref={ref}
      id={optionId(index)}
      role="option"
      aria-selected={isActive}
      tabIndex={-1}
      onPointerMove={() => onPoint(index)}
      onClick={() => onPick(index)}
      // The text keeps the focus and its keys work the menu. This is for whatever focuses a line itself.
      onKeyDown={(event) => {
        if (event.key === "Enter") onPick(index);
      }}
      className={cx(
        "flex cursor-pointer items-center gap-2.5 rounded-sm px-2 py-[5px] select-none",
        isActive && "bg-hover",
      )}
    >
      <Glyph icon={entry.icon} />
      <span className="min-w-0 flex-1">
        <span className="block truncate">{entry.label}</span>
        <span className="block truncate text-xs text-ink-muted">{entry.hint}</span>
      </span>
      {entry.shortcut !== null && <Kbd>{entry.shortcut}</Kbd>}
    </div>
  );
}

/** The entries under the headings of their groups, each with its place in the whole list. */
function grouped(entries: readonly Entry[]) {
  const groups = new Map<string, { entry: Entry; index: number }[]>();
  entries.forEach((entry, index) => {
    groups.set(entry.group, [...(groups.get(entry.group) ?? []), { entry, index }]);
  });
  return [...groups];
}

/** The list of a menu that opens while typing. It never takes the focus from the text. */
export function SuggestMenu({ editor, sources }: { editor: Editor; sources: readonly Source[] }) {
  const open = useEditorValue(editor, openMenu);
  const menu = useRef<HTMLDivElement>(null);
  const [position, setPosition] = useState<CSSProperties | null>(null);
  const from = open?.from ?? null;
  const count = open?.entries.length ?? 0;
  useLayoutEffect(() => {
    setPosition(from !== null && menu.current ? place(editor, from, menu.current) : null);
  }, [editor, from, count]);
  if (!open) return null;
  const label = sources.find(({ name }) => name === open.source)?.label ?? "";
  return (
    <div
      ref={menu}
      id={MENU_ID}
      role="listbox"
      aria-label={label}
      tabIndex={-1}
      onMouseDown={(event) => event.preventDefault()}
      style={position ?? { visibility: "hidden" }}
      className="fixed z-(--layer-overlay) max-h-[min(336px,calc(100dvh-24px))] w-[min(308px,calc(100vw-24px))] overflow-y-auto rounded-md border border-line bg-surface p-1 text-sm text-ink shadow-md"
    >
      {grouped(open.entries).map(([group, lines]) => (
        <div key={group} role="group" aria-label={group}>
          <div className="px-2 pt-2 pb-1 text-xs font-semibold text-ink-faint">{group}</div>
          {lines.map(({ entry, index }) => (
            <Option
              key={entry.id}
              entry={entry}
              index={index}
              isActive={index === open.index}
              onPoint={(at) => pointAt(editor, at)}
              onPick={(at) => pick(editor, sources, at)}
            />
          ))}
        </div>
      ))}
      {count === 0 && <div className="px-2 py-1.5 text-ink-muted">Nothing found</div>}
    </div>
  );
}
