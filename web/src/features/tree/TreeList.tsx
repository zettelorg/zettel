import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  type CSSProperties,
  type FocusEvent,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
} from "react";

import { useRowWindow } from "@/lib/rowWindow";
import { NARROW_QUERY, useMediaQuery } from "@/lib/useMediaQuery";
import { cx } from "@/ui";

import { focusStill } from "@/lib/focus";
import type { RowList } from "./drop-target";
import type { ItemRow, Row } from "./rows";
import { clickPick, isSelectable, selectIntent } from "./selection";
import { keyIntent, typeAhead, type KeyIntent } from "./tree-keys";
import type { Selecting } from "./use-selecting";

/** Rows are taller where a finger has to hit them: the same rule as `--row-h` in the tokens. */
export function useRowHeight(): number {
  return useMediaQuery(`${NARROW_QUERY}, (pointer: coarse)`) ? 40 : 30;
}

/** How long letters typed one after the other count as one word. */
const TYPING_PAUSE = 600;

/** Where a row is drawn, and whether Tab stops on it. */
export interface RowSlot {
  style: CSSProperties;
  tabIndex: 0 | -1;
}

/**
 * The attributes that make an element a row of the tree. Spread them on the row's element, which
 * needs no handlers of its own: the tree hears the clicks, the keys and the focus of all its rows.
 */
export function itemProps(row: ItemRow, slot: RowSlot) {
  return {
    role: "treeitem",
    "data-row": row.key,
    "aria-level": row.level,
    "aria-posinset": row.posinset,
    "aria-setsize": row.setsize,
    ...(row.twist !== "none" && { "aria-expanded": row.twist === "open" }),
    tabIndex: slot.tabIndex,
    style: slot.style,
  } as const;
}

export interface TreeListProps {
  /** The name of the tree for screen readers. */
  label: string;
  list: RowList;
  /** The row Tab stops on. `null`, or a row that is gone: the first one. */
  focused: string | null;
  onFocus: (key: string) => void;
  onToggle: (key: string) => void;
  /**
   * A key asked for more than moving focus or opening a row, or a row was clicked, which is the
   * same as Enter on it: the owner does it.
   */
  onIntent: (intent: Exclude<KeyIntent, { do: "focus" | "toggle" }>) => void;
  /** Lets several rows be selected. Without it a click with Ctrl or Shift is the link's. */
  selecting?: Selecting;
  /** Whenever this number changes, the row of `focused` takes focus and is scrolled into view. */
  take?: number;
  /** A row to scroll into view whenever `token` changes, once the row is there. */
  reveal?: { key: string; token: string } | null;
  children: (row: Row, slot: RowSlot) => ReactNode;
  /** What is drawn over the rows, at positions of its own. */
  overlay?: ReactNode;
  /** What stands over the rows and is none of them, so it is outside of the tree: it scrolls along. */
  above?: ReactNode;
  className?: string;
}

const isTyped = (event: KeyboardEvent) =>
  event.key.length === 1 && event.key !== " " && !event.altKey && !event.ctrlKey && !event.metaKey;

/**
 * Whether the key was pressed in the tree itself, and not in a field or a button on a row. Focus
 * can be on the tree around the rows, as after a right click: the keys go on from the row that
 * had it.
 */
function isOnRow(event: KeyboardEvent): boolean {
  if (event.target === event.currentTarget) return true;
  return event.target instanceof HTMLElement && event.target.getAttribute("role") === "treeitem";
}

/** The row a click or a focus landed on, if it was on a row. */
function keyAt(target: EventTarget): string | null {
  const row = target instanceof Element ? target.closest("[data-row]") : null;
  return row?.getAttribute("data-row") ?? null;
}

/** Whether a button or a field on a row was clicked, which answers by itself. */
const isOnControl = ({ target }: MouseEvent): boolean =>
  target instanceof Element && target.closest("button, input") !== null;

/** Whether a click is left to the link: it is to open somewhere else, in a new tab or window. */
const isForLink = (event: MouseEvent): boolean =>
  event.ctrlKey || event.metaKey || event.shiftKey || event.altKey;

function rowElement(tree: HTMLElement | null, key: string): HTMLElement | null {
  return tree?.querySelector<HTMLElement>(`[data-row="${CSS.escape(key)}"]`) ?? null;
}

/** Puts focus on a row, wherever it is in the document, and says whether the row was there. */
export function focusRow(key: string): boolean {
  const row = rowElement(document.body, key);
  focusStill(row);
  return row !== null;
}

/** The row at `at`, or the nearest one before or after it that focus can be on. */
function nearestItem(list: RowList, at: number): string | null {
  const from = Math.min(at, list.rows.length - 1);
  for (let step = 0; step < list.rows.length; step += 1) {
    for (const index of [from - step, from + step]) {
      const row = list.rows[index];
      if (row !== undefined && row.kind !== "label") return row.key;
    }
  }
  return null;
}

/**
 * The row that was closed over the row `key`: the nearest one it was inside of that is closed
 * now. `before` is the list in which `key` still stood. `null` when the row went another way.
 */
function closedOver(before: RowList, now: RowList, key: string): string | null {
  const at = before.index.get(key);
  const row = at === undefined ? undefined : before.rows[at];
  if (at === undefined || row === undefined || row.kind === "label") return null;
  let level = row.level;
  for (let index = at - 1; index >= 0 && level > 1; index -= 1) {
    const above = before.rows[index];
    if (above === undefined || above.kind === "label" || above.level >= level) continue;
    level = above.level;
    const there = now.rows[now.index.get(above.key) ?? -1];
    if (there !== undefined && there.kind !== "label" && there.twist === "closed") return above.key;
  }
  return null;
}

function firstItem(list: RowList): string | null {
  for (const row of list.rows) if (row.kind !== "label") return row.key;
  return null;
}

/**
 * A tree of rows that all have one height, of which only those near the window are in the
 * document: 10,000 pages cost what 50 do. Focus is on one row at a time and moves with the arrow
 * keys, Home, End and by typing a name, as the tree pattern of the ARIA practices has it. The row
 * with focus stays in the document when it is scrolled away, so the keys go on from there.
 */
export function TreeList(props: TreeListProps) {
  const { list, onFocus, onToggle, onIntent, selecting, reveal = null, take = 0 } = props;
  const rowHeight = useRowHeight();
  const tree = useRef<HTMLDivElement>(null);
  const focused =
    props.focused !== null && list.index.has(props.focused) ? props.focused : firstItem(list);
  const pinnedIndex = focused === null ? null : (list.index.get(focused) ?? null);
  const { scrollRef, totalHeight, rows, scrollToIndex } = useRowWindow({
    count: list.rows.length,
    rowHeight,
    pinnedIndex,
  });

  /** Set by a key that moves focus: the row gets it once it is drawn. */
  const follow = useRef(false);
  /** Whether focus is in the tree, as far as it was told. */
  const within = useRef(false);
  const typed = useRef({ text: "", at: 0 });

  const moveTo = useCallback(
    (key: string) => {
      follow.current = true;
      onFocus(key);
      const at = list.index.get(key);
      if (at !== undefined) scrollToIndex(at);
    },
    [list, onFocus, scrollToIndex],
  );

  /** Where the focused row stood when it was last drawn, to find its neighbour once it is gone. */
  const stood = useRef(0);
  /** The rows as they were when the focused row was last among them. */
  const seen = useRef(list);
  const taken = useRef(take);

  // After the rows are drawn: a row the keys moved to takes focus, and so does one the owner
  // gave focus to. When the row that had focus is gone, as when somebody else removed its page,
  // the row that now stands in its place has it, and not the first row of a long tree.
  useLayoutEffect(() => {
    if (props.focused !== null && !list.index.has(props.focused)) {
      // A row that was closed over it comes first: focus stays with what the person was in.
      const near =
        closedOver(seen.current, list, props.focused) ?? nearestItem(list, stood.current);
      if (near !== null) onFocus(near);
      return;
    }
    seen.current = list;
    const at = focused === null ? undefined : list.index.get(focused);
    if (focused === null || at === undefined) return;
    stood.current = at;
    const asked = taken.current !== take;
    taken.current = take;
    const lost = within.current && document.activeElement === document.body;
    if (follow.current || lost || asked) {
      focusStill(rowElement(tree.current, focused));
    }
    if (lost || asked) scrollToIndex(at);
    follow.current = false;
  });

  const revealed = useRef<string | null>(null);
  const revealAt = reveal === null ? undefined : list.index.get(reveal.key);
  useEffect(() => {
    if (reveal === null || revealAt === undefined || revealed.current === reveal.token) return;
    revealed.current = reveal.token;
    scrollToIndex(revealAt);
  }, [reveal, revealAt, scrollToIndex]);

  function onType(event: KeyboardEvent, from: string) {
    const now = Date.now();
    const text = now - typed.current.at > TYPING_PAUSE ? event.key : typed.current.text + event.key;
    typed.current = { text, at: now };
    const found = typeAhead(list, from, text);
    if (found !== null) moveTo(found);
  }

  /** Whether the key was one that selects rows, or lets go of them. */
  function onSelectKey(event: KeyboardEvent, from: string): boolean {
    const intent = selecting === undefined ? null : selectIntent(list, from, event);
    if (intent === null || selecting?.select(intent, from) !== true) return false;
    event.preventDefault();
    // Escape would close what the tree is in as well, as the sidebar is on a narrow screen.
    event.stopPropagation();
    if (intent.do === "range") moveTo(intent.key);
    return true;
  }

  function onKeyDown(event: KeyboardEvent) {
    if (focused === null || !isOnRow(event) || onSelectKey(event, focused)) return;
    // A space belongs to the name that is being typed. By itself it is the row's own key.
    const typing = typed.current.text !== "" && Date.now() - typed.current.at <= TYPING_PAUSE;
    if (isTyped(event) || (event.key === " " && typing)) {
      event.preventDefault();
      onType(event, focused);
      return;
    }
    const intent = keyIntent(list, focused, event);
    if (intent === null) return;
    event.preventDefault();
    if (intent.do === "focus") moveTo(intent.key);
    else if (intent.do === "toggle") onToggle(intent.key);
    else onIntent(intent);
  }

  function onClick(event: MouseEvent) {
    const row = list.rows[list.index.get(keyAt(event.target) ?? "") ?? -1];
    if (row === undefined || row.kind === "label" || isOnControl(event)) return;
    const pick = clickPick(event);
    if (selecting !== undefined && pick !== null && isSelectable(row)) {
      event.preventDefault();
      moveTo(row.key);
      selecting.select({ do: pick, key: row.key }, null);
      return;
    }
    if (isForLink(event)) return;
    // A link on the row says where it leads, for the browser's own ways of opening it. A plain
    // click is the owner's to carry out, as Enter is.
    event.preventDefault();
    onIntent({ do: "activate", row });
  }

  function onFocusIn(event: FocusEvent) {
    within.current = true;
    const key = keyAt(event.target);
    if (key !== null && key !== focused) onFocus(key);
  }

  return (
    <div
      ref={scrollRef}
      className={cx("relative min-h-0 flex-1 overflow-y-auto overscroll-contain", props.className)}
    >
      <div
        ref={tree}
        role="tree"
        aria-label={props.label}
        aria-multiselectable={selecting !== undefined || undefined}
        style={{ height: totalHeight }}
        className="relative outline-none"
        // Tab stops on one row, never on the tree around the rows.
        tabIndex={-1}
        onKeyDown={onKeyDown}
        // With Shift the browser would select text as well, from wherever that began. In a field it should.
        onMouseDown={(event) => {
          if (selecting !== undefined && event.shiftKey && !isOnControl(event))
            event.preventDefault();
        }}
        onClick={onClick}
        onFocus={onFocusIn}
        onBlur={(event) => {
          // Focus that goes nowhere stays the tree's: the row that had it may just be gone.
          if (event.relatedTarget !== null || event.target.isConnected) within.current = false;
        }}
      >
        {rows.map(({ index, top }) => {
          const row = list.rows[index];
          if (row === undefined) return null;
          return props.children(row, {
            style: { top, height: rowHeight - 1 },
            tabIndex: row.key === focused ? 0 : -1,
          });
        })}
        {props.overlay}
      </div>
      {props.above}
    </div>
  );
}
