import { Dialog as BaseDialog } from "@base-ui/react/dialog";
import { Search } from "lucide-react";
import {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
} from "react";

import { cx } from "./cx";
import { Icon } from "./Icon";
import { Kbd } from "./Kbd";
import { keepFocus, stayInBox, usePaletteFocus } from "./palette-focus";
import { menuLabel, overlayPopup, scrim } from "./recipes";

/** Rows under one heading. */
export interface PaletteGroup<Row> {
  id: string;
  label: string;
  rows: readonly Row[];
}

/** Where a chosen row is to open: in place of this screen, or next to it. */
export type PaletteTarget = "here" | "new_tab";

export interface PaletteProps<Row> {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** Names the dialog and its box for screen readers. */
  label: string;
  placeholder: string;
  text: string;
  /** With where the caret is in it, when that is known. */
  onTextChange: (text: string, caret: number | null) => void;
  /**
   * Where to put the caret, when the owner made the text another one than was typed: a text
   * that is set from outside would have it at its end. `null` leaves it where it is.
   */
  caret?: number | null;
  /** What to list, as it is: the palette neither filters nor orders. */
  groups: readonly PaletteGroup<Row>[];
  /** One text per row. */
  rowKey: (row: Row) => string;
  /** Where a row leads, for the rows that are links: the browser can then open them itself. */
  rowHref?: (row: Row) => string | undefined;
  renderRow: (row: Row) => ReactNode;
  /** The rows are those of an earlier text. They are shown dimmed and cannot be chosen. */
  dimmed?: boolean;
  /** The same for one row, among others that can be chosen. */
  rowDimmed?: (row: Row) => boolean;
  /** Something between the box and the list that belongs to what is asked, such as filters. */
  below?: ReactNode;
  /** An input method begins to put a word together, or has finished one. */
  onComposing?: (now: boolean) => void;
  /**
   * Escape. Whoever has something of their own to take back first, as a filter, does so and
   * answers `true`. Otherwise the palette empties the box, and closes when that is empty.
   */
  onEscape?: () => boolean;
  /**
   * The key of the selected row, or `null` while none is. The owner holds it: which row Enter
   * opens is too important to be decided by how a list was drawn.
   */
  selected: string | null;
  /** The pointer moved onto a row. */
  onSelect: (row: Row) => void;
  /** An arrow key: 1 or -1. A page key: as many rows as a page holds, up or down. */
  onMove: (by: number) => void;
  /** Enter, with Ctrl or Cmd for a new tab. The owner knows what is selected, and whether to wait. */
  onEnter: (target: PaletteTarget) => void;
  /** A row was clicked. */
  onChoose: (row: Row) => void;
  /** For the keys only its owner knows. */
  onKey?: (event: KeyboardEvent<HTMLInputElement>) => void;
  /** A line in the list's place or below it: why nothing is listed, or what is missing. */
  note?: ReactNode;
  /** It is above the list: something in it can be pressed, and what is listed later must not move that. */
  noteFirst?: boolean;
  /** Said to a screen reader when it changes, without moving focus. */
  announcement?: string;
  footer?: ReactNode;
}

/**
 * A key this soon after a composition ended is the one that ended it. Nobody presses a key twice
 * in so short a time.
 */
const JUST_COMPOSED_MS = 100;
/** What a browser calls a key that an input method has taken for itself. */
const BY_INPUT_METHOD = "Process";
/** How many rows a page key moves by. */
const PAGE = 8;
const steps: Partial<Record<string, number>> = {
  ArrowDown: 1,
  ArrowUp: -1,
  PageDown: PAGE,
  PageUp: -PAGE,
};

const viewport =
  "fixed inset-0 z-(--layer-overlay) grid justify-items-center shell:items-start shell:px-4 shell:pt-[11vh] shell:pb-4";
const option =
  "grid min-h-9 cursor-default grid-cols-[auto_minmax(0,1fr)_auto] items-center gap-x-2.5 rounded-sm px-2 py-1.5 text-base text-ink outline-none select-none aria-selected:bg-hover pointer-coarse:min-h-11";

/** A click that asks the browser for a tab or a window of its own. */
const opensElsewhere = (event: MouseEvent) =>
  event.metaKey || event.ctrlKey || event.shiftKey || event.button !== 0;

/** Moves the list just far enough for the selected row to be in view, its heading included. */
function showRow(list: HTMLElement, row: HTMLElement, first: boolean): void {
  // The list is what the row's place is counted from.
  const top = row.offsetTop;
  if (first || top < list.scrollTop) list.scrollTop = first ? 0 : top - 4;
  const bottom = top + row.offsetHeight;
  if (bottom > list.scrollTop + list.clientHeight) list.scrollTop = bottom - list.clientHeight + 4;
}

/**
 * A box to type in above a list to choose from, over the page: for finding one thing among many
 * and going there. Focus stays in the box, and the arrow keys move a selection through the list;
 * Enter chooses, Ctrl or Cmd + Enter chooses for a new tab, Escape empties the box first and
 * closes next. On a narrow screen it fills the window.
 *
 * It is a combobox with a listbox of groups, drawn here and decided elsewhere: its owner says
 * what is listed and which row is selected, and is told every key that could change either.
 */
export function Palette<Row>({
  open,
  onOpenChange,
  label,
  placeholder,
  text,
  onTextChange,
  groups,
  rowKey,
  rowHref,
  renderRow,
  dimmed = false,
  rowDimmed,
  below,
  onComposing,
  onEscape,
  caret = null,
  selected,
  onSelect,
  onMove,
  onEnter,
  onChoose,
  onKey,
  note,
  noteFirst = false,
  announcement,
  footer,
}: PaletteProps<Row>) {
  const id = useId();
  const said = note != null && (
    <div className="px-2 py-2.5 text-sm text-ink-muted" data-palette-part="note">
      {note}
    </div>
  );
  const [takeFocus, giveFocusBack, toBox, caretTo] = usePaletteFocus(open);
  // After the text was drawn, which would leave the caret at its end.
  useLayoutEffect(() => {
    if (caret !== null) caretTo(caret);
  }, [caret, text, caretTo]);
  const list = useRef<HTMLDivElement>(null);
  /** When the last composition of an input method ended. */
  const composedAt = useRef(-Infinity);
  const keys = groups.flatMap((group) => group.rows.map(rowKey));
  const optionId = (key: string) => `${id}-row-${keys.indexOf(key)}`;
  const active = selected !== null && keys.includes(selected) ? optionId(selected) : undefined;
  const isFirst = selected === keys[0];

  // The selection moved, by a key or because the rows changed: it has to be in view.
  useEffect(() => {
    const row = active === undefined ? null : document.getElementById(active);
    if (list.current !== null && row !== null) showRow(list.current, row, isFirst);
  }, [active, isFirst]);

  const keyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    // A key that an input method takes belongs to it, and so does the one that ends a
    // composition. Safari sends that one after the composition has ended, a moment later.
    const justComposed = event.timeStamp - composedAt.current < JUST_COMPOSED_MS;
    if (event.nativeEvent.isComposing || event.key === BY_INPUT_METHOD || justComposed) return;
    const step = steps[event.key];
    if (step !== undefined) {
      event.preventDefault();
      onMove(step);
    } else if (event.key === "Enter") {
      event.preventDefault();
      onEnter(event.metaKey || event.ctrlKey ? "new_tab" : "here");
    } else {
      onKey?.(event);
    }
  };

  const click = (event: MouseEvent, row: Row) => {
    // The browser follows the link, to where the person asked for.
    const off = dimmed || rowDimmed?.(row) === true;
    if (opensElsewhere(event) && !off) return;
    event.preventDefault();
    if (!off) onChoose(row);
  };

  return (
    <BaseDialog.Root
      open={open}
      onOpenChange={(next, { reason }) => {
        const escaped = !next && reason === "escape-key";
        if (!escaped) onOpenChange(next);
        else if (onEscape?.() === true) return;
        else if (text !== "") onTextChange("", 0);
        else onOpenChange(next);
      }}
    >
      <BaseDialog.Portal>
        {/* Forced, as in `Dialog`: on a screen of the shell it counts as a nested dialog. */}
        <BaseDialog.Backdrop forceRender className={scrim} />
        <BaseDialog.Viewport className={viewport}>
          <BaseDialog.Popup
            aria-label={label}
            finalFocus={giveFocusBack}
            onBlur={open ? keepFocus : undefined}
            onMouseDown={stayInBox}
            onClick={toBox}
            className={cx(
              overlayPopup,
              // Where it fills the window, its own surface reaches the edges of a phone's screen.
              "h-full max-w-[40rem] rounded-none border-0 pt-(--safe-top) pr-(--safe-right) pb-(--safe-bottom) pl-(--safe-left) shell:h-auto shell:max-h-full shell:rounded-lg shell:border shell:p-0",
            )}
          >
            <div className="flex h-13 shrink-0 items-center gap-2.5 border-b border-line px-3.5">
              <Icon icon={Search} size="lg" className="text-ink-faint" />
              <input
                ref={takeFocus}
                role="combobox"
                aria-label={label}
                aria-expanded="true"
                aria-controls={`${id}-list`}
                aria-autocomplete="list"
                aria-activedescendant={active}
                autoComplete="off"
                autoCapitalize="off"
                spellCheck={false}
                enterKeyHint="go"
                placeholder={placeholder}
                // What is typed runs the way of its script. The placeholder is in English.
                dir={text === "" ? "ltr" : "auto"}
                value={text}
                onChange={(event) => onTextChange(event.target.value, event.target.selectionStart)}
                onCompositionStart={() => onComposing?.(true)}
                onCompositionEnd={(event) => {
                  composedAt.current = event.timeStamp;
                  onComposing?.(false);
                }}
                onKeyDown={keyDown}
                className="h-full min-w-0 flex-1 bg-transparent text-lg text-ink outline-none placeholder:text-ink-faint"
              />
              {/* Named by what it shows, so that saying its key presses it. */}
              <BaseDialog.Close className="shrink-0 rounded-xs text-sm font-medium text-ink-muted focus-visible:outline-2 focus-visible:outline-accent-text pointer-coarse:grid pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:place-items-center pointer-coarse:px-1">
                <Kbd className="pointer-coarse:hidden">Esc</Kbd>
                <span className="sr-only pointer-coarse:hidden"> to close</span>
                <span className="hidden pointer-coarse:inline">Close</span>
              </BaseDialog.Close>
            </div>
            {/* A press on one of its buttons leaves the focus with the box, or brings it back. */}
            {below != null && (
              <div className="contents" data-palette-part="below">
                {below}
              </div>
            )}
            <div role="status" aria-live="polite" className="sr-only">
              {announcement}
            </div>
            <div
              ref={list}
              // Not a stop of its own on the way through: the arrow keys work from the box.
              tabIndex={-1}
              className="relative min-h-0 flex-1 overflow-y-auto overscroll-contain p-1 shell:max-h-[min(27rem,56vh)] shell:flex-none"
            >
              {noteFirst && said}
              <div
                id={`${id}-list`}
                role="listbox"
                aria-label={label}
                className={cx("transition-opacity", dimmed && "opacity-45")}
              >
                {groups.map((group) => (
                  <div key={group.id} role="group" aria-labelledby={`${id}-${group.id}`}>
                    <div id={`${id}-${group.id}`} role="presentation" className={menuLabel}>
                      {group.label}
                    </div>
                    {group.rows.map((row) => {
                      const key = rowKey(row);
                      const off = dimmed || rowDimmed?.(row) === true;
                      const href = rowHref?.(row);
                      const Row = href === undefined ? "div" : "a";
                      return (
                        <Row
                          key={key}
                          id={optionId(key)}
                          role="option"
                          aria-selected={key === selected && !off}
                          aria-disabled={off || undefined}
                          {...(href !== undefined && { href, tabIndex: -1, draggable: false })}
                          className={cx(option, off && !dimmed && "opacity-45")}
                          onPointerMove={() => {
                            if (key !== selected) onSelect(row);
                          }}
                          // Focus stays in the box.
                          onMouseDown={(event) => event.preventDefault()}
                          onClick={(event) => click(event, row)}
                        >
                          {renderRow(row)}
                        </Row>
                      );
                    })}
                  </div>
                ))}
              </div>
              {!noteFirst && said}
            </div>
            {footer != null && (
              <footer className="flex shrink-0 flex-wrap items-center gap-x-3.5 gap-y-1 border-t border-line px-3 py-2 text-xs text-ink-muted">
                {footer}
              </footer>
            )}
          </BaseDialog.Popup>
        </BaseDialog.Viewport>
      </BaseDialog.Portal>
    </BaseDialog.Root>
  );
}
