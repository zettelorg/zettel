import type { Editor } from "@tiptap/core";
import { useLayoutEffect, useRef } from "react";

import { bringIntoView } from "@/lib/focus";
import { cx, Icon, Kbd } from "@/ui";

import { type Drawn, drawnWith } from "../slash/looks";
import { type Entry, type Open, optionId, pick, pointAt } from "./suggest";

function Glyph({ icon }: { icon: Drawn["icon"] }) {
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
  const { icon, hint } = drawnWith(entry.look);
  useLayoutEffect(() => {
    if (isActive) bringIntoView(ref.current);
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
      <Glyph icon={icon} />
      <span className="min-w-0 flex-1">
        <span className="block truncate">{entry.label}</span>
        <span className="block truncate text-xs text-ink-muted">{hint}</span>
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

/** The entries of an open menu, under the headings of their groups. Fetched with `format/formatParts.ts`. */
export const MenuLines = ({ editor, open }: { editor: Editor; open: Open }) =>
  grouped(open.entries).map(([group, lines]) => (
    <div key={group} role="group" aria-label={group}>
      <div className="px-2 pt-2 pb-1 text-xs font-semibold text-ink-faint">{group}</div>
      {lines.map(({ entry, index }) => (
        <Option
          key={entry.id}
          entry={entry}
          index={index}
          isActive={index === open.index}
          onPoint={(at) => pointAt(editor, at)}
          onPick={(at) => pick(editor, at)}
        />
      ))}
    </div>
  ));
