import { Autocomplete } from "@base-ui/react/autocomplete";
import { Dialog as BaseDialog } from "@base-ui/react/dialog";
import { Search } from "lucide-react";
import {
  useEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
} from "react";

import { cx } from "./cx";
import { Icon } from "./Icon";
import { Kbd } from "./Kbd";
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
  onTextChange: (text: string) => void;
  /** What to list, as it is: the palette neither filters nor orders. */
  groups: readonly PaletteGroup<Row>[];
  /** One text per row. The highlight stays on a row with the same key when the rows change. */
  rowKey: (row: Row) => string;
  /** Where a row leads, for the rows that are links: the browser can then open them itself. */
  rowHref?: (row: Row) => string | undefined;
  renderRow: (row: Row) => ReactNode;
  /** The rows are those of an earlier text. They are shown dimmed and cannot be chosen. */
  dimmed?: boolean;
  onChoose: (row: Row, target: PaletteTarget) => void;
  /** For the keys only its owner knows. `row` is the highlighted one. */
  onKey?: (event: KeyboardEvent<HTMLInputElement>, row: Row | null) => void;
  /** A line in the list's place or below it: why nothing is listed, or what is missing. */
  note?: ReactNode;
  /** Said to a screen reader when it changes, without moving focus. */
  announcement?: string;
  footer?: ReactNode;
}

/**
 * What stands for a row in Base UI, which tells rows apart by identity: the same object for the
 * same key for as long as the key is listed, so the highlight follows its row when rows change.
 */
interface Handle {
  key: string;
}

/** A group as Base UI reads it. */
interface Listed {
  id: string;
  label: string;
  items: Handle[];
}

function handleOf(handles: Map<string, Handle>, key: string): Handle {
  const known = handles.get(key);
  if (known !== undefined) return known;
  const handle = { key };
  handles.set(key, handle);
  return handle;
}

const viewport =
  "fixed inset-0 z-(--layer-overlay) grid justify-items-center shell:items-start shell:px-4 shell:pt-[11vh] shell:pb-4";
const option =
  "grid min-h-9 cursor-default grid-cols-[auto_minmax(0,1fr)_auto] items-center gap-x-2.5 rounded-sm px-2 py-1.5 text-base text-ink outline-none select-none pointer-coarse:min-h-11";
/** Only a row that can be chosen looks chosen. */
const highlight = "data-highlighted:bg-hover";

/** A click that asks the browser for a tab or a window of its own. */
const opensElsewhere = (event: MouseEvent) =>
  event.metaKey || event.ctrlKey || event.shiftKey || event.button !== 0;

/**
 * A box to type in above a list to choose from, over the page: for finding one thing among many
 * and going there. The arrow keys move through the list while focus stays in the box; Enter
 * chooses, Ctrl or Cmd + Enter chooses for a new tab, Escape empties the box first and closes
 * next. On a narrow screen it fills the window.
 *
 * Its owner decides what is listed for the text. The first row is highlighted after each key,
 * and a highlight the person moved stays on its row while rows come and go around it.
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
  onChoose,
  onKey,
  note,
  announcement,
  footer,
}: PaletteProps<Row>) {
  const highlighted = useRef<string | null>(null);
  const [handles] = useState(() => new Map<string, Handle>());
  const rows = new Map(groups.flatMap((group) => group.rows.map((row) => [rowKey(row), row])));
  const items: Listed[] = groups.map(({ id, label: name, rows: own }) => ({
    id,
    label: name,
    items: own.map((row) => handleOf(handles, rowKey(row))),
  }));
  // What is no longer listed is forgotten once the list is drawn without it.
  useEffect(() => {
    for (const key of handles.keys()) if (!rows.has(key)) handles.delete(key);
  });

  /** Whether the key was the palette's own, so that Base UI must not act on it as well. */
  const keyDown = (event: KeyboardEvent<HTMLInputElement>): boolean => {
    // A key that ends a composition belongs to the input method.
    if (event.nativeEvent.isComposing) return false;
    const key = dimmed ? null : highlighted.current;
    const row = key === null ? null : (rows.get(key) ?? null);
    if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
      event.preventDefault();
      if (row !== null) onChoose(row, "new_tab");
      return true;
    }
    // A space in an empty box is typed: Base UI would take it for choosing the row.
    if (event.key === " ") return true;
    onKey?.(event, row);
    return false;
  };

  const click = (event: MouseEvent, row: Row) => {
    // The browser follows the link, to where the person asked for.
    if (opensElsewhere(event) && !dimmed) return;
    event.preventDefault();
    if (!dimmed) onChoose(row, "here");
  };

  return (
    <BaseDialog.Root
      open={open}
      onOpenChange={(next, { reason }) => {
        if (!next && reason === "escape-key" && text !== "") onTextChange("");
        else onOpenChange(next);
      }}
    >
      <BaseDialog.Portal>
        {/* The shell is inside the root of its drawer, which makes every dialog in it a nested
            one to Base UI, and a nested dialog gets no backdrop unless it is forced. */}
        <BaseDialog.Backdrop forceRender className={scrim} />
        <BaseDialog.Viewport className={viewport}>
          <BaseDialog.Popup
            aria-label={label}
            className={cx(
              overlayPopup,
              "h-full max-w-[40rem] rounded-none border-0 shell:h-auto shell:max-h-full shell:rounded-lg shell:border",
            )}
          >
            <Autocomplete.Root
              inline
              open
              items={items}
              filter={null}
              autoHighlight="always"
              keepHighlight
              value={text}
              onValueChange={(next, { reason }) => {
                // Choosing a row would write its key into the box.
                if (reason !== "item-press") onTextChange(next);
              }}
              itemToStringValue={({ key }: Handle) => key}
              onItemHighlighted={(handle) => {
                highlighted.current = handle?.key ?? null;
              }}
            >
              <div className="flex h-13 shrink-0 items-center gap-2.5 border-b border-line px-3.5">
                <Icon icon={Search} size="lg" className="text-ink-faint" />
                <Autocomplete.Input
                  aria-label={label}
                  placeholder={placeholder}
                  // What is typed runs the way of its script. The placeholder is in English.
                  dir={text === "" ? "ltr" : "auto"}
                  onKeyDown={(event) => {
                    if (keyDown(event)) event.preventBaseUIHandler();
                  }}
                  className="h-full min-w-0 flex-1 bg-transparent text-lg text-ink outline-none placeholder:text-ink-faint"
                />
                {/* Named by what it shows, so that saying its key presses it. */}
                <BaseDialog.Close className="shrink-0 rounded-xs focus-visible:outline-2 focus-visible:outline-accent-text">
                  <Kbd>Esc</Kbd>
                  <span className="sr-only"> to close</span>
                </BaseDialog.Close>
              </div>
              <Autocomplete.Status className="sr-only">{announcement}</Autocomplete.Status>
              <div className="min-h-0 flex-1 scroll-py-1 overflow-y-auto overscroll-contain p-1 shell:max-h-[min(27rem,56vh)] shell:flex-none">
                <Autocomplete.List
                  aria-label={label}
                  className={cx("outline-none transition-opacity", dimmed && "opacity-45")}
                >
                  {(group: Listed) => (
                    <Autocomplete.Group key={group.id} items={group.items}>
                      <Autocomplete.GroupLabel className={menuLabel}>
                        {group.label}
                      </Autocomplete.GroupLabel>
                      <Autocomplete.Collection>
                        {(handle: Handle) => {
                          const row = rows.get(handle.key);
                          if (row === undefined) return null;
                          const href = rowHref?.(row);
                          return (
                            <Autocomplete.Item
                              key={handle.key}
                              value={handle}
                              disabled={dimmed}
                              className={cx(option, !dimmed && highlight)}
                              onClick={(event) => click(event, row)}
                              {...(href !== undefined && {
                                render: (props) => (
                                  <a {...props} href={href}>
                                    {props.children}
                                  </a>
                                ),
                              })}
                            >
                              {renderRow(row)}
                            </Autocomplete.Item>
                          );
                        }}
                      </Autocomplete.Collection>
                    </Autocomplete.Group>
                  )}
                </Autocomplete.List>
                {note != null && <div className="px-2 py-2.5 text-sm text-ink-muted">{note}</div>}
              </div>
              {footer != null && (
                <footer className="flex shrink-0 flex-wrap items-center gap-x-3.5 gap-y-1 border-t border-line px-3 py-2 text-xs text-ink-muted">
                  {footer}
                </footer>
              )}
            </Autocomplete.Root>
          </BaseDialog.Popup>
        </BaseDialog.Viewport>
      </BaseDialog.Portal>
    </BaseDialog.Root>
  );
}
