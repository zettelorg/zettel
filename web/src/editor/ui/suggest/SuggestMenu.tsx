import type { Editor } from "@tiptap/core";
import { useEffect } from "react";

import { cx } from "@/ui";

import { floating, useFloating, type Where } from "../floating";
import type { LazyFormat } from "../format/lazy";
import { useStore } from "../store";
import { useEditorValue } from "../useEditorValue";
import { type Look, MENU_ID, openMenu, optionId, pick, type Source } from "./suggest";

/** The sign that was typed to ask: the menu hangs below it. */
const signOf: Where = (state) => {
  const open = openMenu(state);
  return open && { from: open.from, to: open.from };
};

/** What tells pages or people of one name apart. A block has a name of its own. */
const apart = (look: Look): string => {
  switch (look.is) {
    case "block":
      return "";
    case "page":
      return look.place;
    case "person":
      return look.hint;
  }
};

const intoView = (line: HTMLElement | null): void => line?.scrollIntoView({ block: "nearest" });

interface MenuProps {
  editor: Editor;
  sources: readonly Source[];
  /** What draws the lines of the list comes with. */
  lazy: LazyFormat;
}

/**
 * The list of a menu that opens while typing. It never takes the focus from the text. The names are
 * there with the first key, and every key works on them, also while what draws its lines is fetched, or where that
 * cannot be: they stand below each other then, without their signs.
 */
export function SuggestMenu({ editor, sources, lazy }: MenuProps) {
  const fetched = useStore(lazy.state);
  const open = useEditorValue(editor, openMenu);
  const menu = useFloating(editor, signOf);
  const isOpen = open !== null;
  useEffect(() => {
    if (isOpen) lazy.demand();
  }, [isOpen, lazy]);
  const count = open?.entries.length ?? 0;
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
      className={`${floating} max-h-[min(336px,calc(100dvh-24px))] w-[min(308px,calc(100vw-24px))] overflow-y-auto rounded-md border border-line bg-surface p-1 text-sm text-ink shadow-md`}
    >
      {fetched.is === "here" ? (
        <fetched.parts.MenuLines editor={editor} open={open} />
      ) : (
        open.entries.map(({ id, label: name, look }, index) => (
          <div
            key={id}
            ref={index === open.index ? intoView : undefined}
            id={optionId(index)}
            role="option"
            aria-selected={index === open.index}
            tabIndex={-1}
            onClick={() => pick(editor, index)}
            onKeyDown={({ key }) => key === "Enter" && pick(editor, index)}
            className={cx(
              "cursor-pointer truncate rounded-sm px-2 py-1",
              index === open.index && "bg-hover",
            )}
          >
            {name}
            {apart(look) !== "" && <span className="text-xs text-ink-muted"> {apart(look)}</span>}
          </div>
        ))
      )}
      {count === 0 && <div className="px-2 py-1.5 text-ink-muted">Nothing found</div>}
    </div>
  );
}
