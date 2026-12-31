import {
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
} from "react";

import { clamp } from "../lib/clamp";
import { readStored, writeStored } from "../lib/storage";
import { cx } from "./cx";

const KEY_STEP = 16;

interface Limits {
  min: number;
  max: number;
  initial: number;
}

function clampSize(size: number, limits: Limits): number {
  return Math.round(clamp(size, limits.min, limits.max));
}

/**
 * What each key does to the width. Any other key is left alone. Up and Down act as on any
 * slider: up is more.
 */
const keySizes: Record<string, (size: number, limits: Limits) => number> = {
  ArrowLeft: (size) => size - KEY_STEP,
  ArrowDown: (size) => size - KEY_STEP,
  ArrowRight: (size) => size + KEY_STEP,
  ArrowUp: (size) => size + KEY_STEP,
  Home: (_size, limits) => limits.min,
  End: (_size, limits) => limits.max,
  Enter: (_size, limits) => limits.initial,
};

/** The width saved under `storageKey`, or the default. Anything unreadable is the default. */
function savedSize(storageKey: string | undefined, limits: Limits): number {
  if (storageKey === undefined) return limits.initial;
  const saved = Number(readStored(storageKey) ?? Number.NaN);
  return Number.isFinite(saved) ? clampSize(saved, limits) : limits.initial;
}

interface ResizeOptions {
  limits: Limits;
  storageKey: string | undefined;
  collapsed: boolean;
}

function useResize({ limits, storageKey, collapsed }: ResizeOptions) {
  // The width belongs to its key: under another key the saved width of that key is read.
  const [sized, setSized] = useState(() => ({
    key: storageKey,
    size: savedSize(storageKey, limits),
  }));
  const [drag, setDrag] = useState<{ x: number; from: number } | null>(null);
  if (sized.key !== storageKey) setSized({ key: storageKey, size: savedSize(storageKey, limits) });
  // The handle is gone while collapsed, and with it the pointerup that would end the drag.
  if (collapsed && drag !== null) setDrag(null);
  const { size } = sized;
  // The width the drag has reached. The last move and the release can arrive before React has
  // rendered the move, and the rendered `size` is then one step behind.
  const reached = useRef(size);

  /** Only what the user did is saved: nothing is written on mount or when the key changes. */
  const resize = (next: number, save: boolean) => {
    const clamped = clampSize(next, limits);
    reached.current = clamped;
    setSized({ key: storageKey, size: clamped });
    if (save && storageKey !== undefined) writeStored(storageKey, String(clamped));
  };
  const endDrag = () => {
    if (drag === null) return;
    setDrag(null);
    resize(reached.current, true);
  };

  return {
    size,
    dragging: drag !== null,
    onPointerDown(event: PointerEvent<HTMLDivElement>) {
      if (event.button !== 0) return;
      event.currentTarget.setPointerCapture(event.pointerId);
      reached.current = size;
      setDrag({ x: event.clientX, from: size });
    },
    onPointerMove(event: PointerEvent<HTMLDivElement>) {
      if (drag !== null) resize(drag.from + event.clientX - drag.x, false);
    },
    onPointerUp: endDrag,
    // The browser took the gesture over, as when a touch turns into a scroll.
    onPointerCancel: endDrag,
    onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
      const next = keySizes[event.key];
      if (next === undefined) return;
      event.preventDefault();
      resize(next(size, limits), true);
    },
    onDoubleClick() {
      resize(limits.initial, true);
    },
  };
}

export interface SplitPaneProps {
  /** The resizable side, on the left. */
  pane: ReactNode;
  /** The rest, which takes the remaining width. */
  children: ReactNode;
  /**
   * Names the pane and makes it a landmark (an `aside`), which then holds the handle as well, so
   * that the handle is not the one thing on the page outside every landmark. Without it the pane
   * is a plain box, and whatever is put into it brings its own meaning.
   */
  paneLabel?: string;
  /** Names the handle for screen readers. */
  label?: string;
  /** Widths in pixels. */
  defaultSize?: number;
  minSize?: number;
  maxSize?: number;
  /**
   * Remembers the width in this browser under this key, until sign-out (`lib/storage.ts`). It is
   * saved when the user lets go of the handle or moves it with a key, never by itself.
   */
  storageKey?: string;
  /** Hides the pane and its handle. `children` stay mounted, so nothing in them is reset. */
  collapsed?: boolean;
  /**
   * Set `--split-min-content` here (`"[--split-min-content:360px]"`) to change the width the
   * content always keeps. The default is 320px.
   */
  className?: string;
  /** For the custom properties that the two columns read. */
  style?: CSSProperties | undefined;
}

/**
 * Two columns with a draggable edge. The handle is a slider whose value is the pane's width: the
 * arrow keys move it 16px, Home and End go to the limits, and Enter or a double click restores
 * the default.
 *
 * The content never gets narrower than `--split-min-content`: in a tight window the pane yields,
 * whatever width was chosen or saved.
 */
export function SplitPane({
  pane,
  children,
  paneLabel,
  label = "Resize sidebar",
  defaultSize = 264,
  minSize = 200,
  maxSize = 440,
  storageKey,
  collapsed = false,
  className,
  style,
}: SplitPaneProps) {
  const limits: Limits = { min: minSize, max: maxSize, initial: defaultSize };
  const { size, dragging, ...handlers } = useResize({ limits, storageKey, collapsed });
  const Side = paneLabel === undefined ? "div" : "aside";
  return (
    <div
      style={style}
      className={cx("flex h-full min-h-0 min-w-0", dragging && "select-none", className)}
    >
      {!collapsed && (
        <Side
          aria-label={paneLabel}
          className="flex h-full max-w-[calc(100%-var(--split-min-content,320px))] min-h-0 shrink-0"
        >
          <div style={{ width: size }} className="h-full min-h-0 min-w-0">
            {pane}
          </div>
          {/* 8px wide for a mouse; on a touch screen the invisible margin makes it 32px. */}
          <div
            {...handlers}
            role="slider"
            aria-orientation="horizontal"
            aria-label={label}
            aria-valuenow={size}
            aria-valuetext={`${size} pixels`}
            aria-valuemin={minSize}
            aria-valuemax={maxSize}
            tabIndex={0}
            data-dragging={dragging || undefined}
            className="group relative z-10 -mx-1 w-2 shrink-0 cursor-col-resize touch-none outline-none pointer-coarse:after:absolute pointer-coarse:after:inset-y-0 pointer-coarse:after:-inset-x-3"
          >
            <span className="absolute inset-y-0 left-1/2 w-0.5 -translate-x-1/2 transition-colors group-hover:bg-line-strong group-focus-visible:bg-accent-text group-data-dragging:bg-accent-text" />
          </div>
        </Side>
      )}
      <div className="h-full min-h-0 min-w-0 flex-1">{children}</div>
    </div>
  );
}
