import {
  useEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
} from "react";

import { cx } from "./cx";

const KEY_STEP = 16;

interface Limits {
  min: number;
  max: number;
  initial: number;
}

function clampSize(size: number, limits: Limits): number {
  return Math.round(Math.min(Math.max(size, limits.min), limits.max));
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

function readSize(storageKey: string | undefined, limits: Limits): number {
  if (storageKey === undefined) return limits.initial;
  try {
    const saved = Number(window.localStorage.getItem(storageKey) ?? Number.NaN);
    return Number.isFinite(saved) ? clampSize(saved, limits) : limits.initial;
  } catch {
    return limits.initial;
  }
}

function writeSize(storageKey: string | undefined, size: number): void {
  if (storageKey === undefined) return;
  try {
    window.localStorage.setItem(storageKey, String(size));
  } catch {
    // Storage is blocked: the width lasts until the page is reloaded.
  }
}

function useResize(limits: Limits, storageKey: string | undefined) {
  const [size, setSize] = useState(() => readSize(storageKey, limits));
  const [dragging, setDragging] = useState(false);
  const drag = useRef<{ x: number; size: number } | null>(null);

  useEffect(() => {
    if (!dragging) writeSize(storageKey, size);
  }, [dragging, size, storageKey]);

  const endDrag = () => {
    drag.current = null;
    setDragging(false);
  };

  return {
    size,
    dragging,
    onPointerDown(event: PointerEvent<HTMLDivElement>) {
      if (event.button !== 0) return;
      event.currentTarget.setPointerCapture(event.pointerId);
      drag.current = { x: event.clientX, size };
      setDragging(true);
    },
    onPointerMove(event: PointerEvent<HTMLDivElement>) {
      const start = drag.current;
      if (start !== null) setSize(clampSize(start.size + event.clientX - start.x, limits));
    },
    onPointerUp: endDrag,
    // The browser took the gesture over, as when a touch turns into a scroll.
    onPointerCancel: endDrag,
    onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
      const next = keySizes[event.key];
      if (next === undefined) return;
      event.preventDefault();
      setSize(clampSize(next(size, limits), limits));
    },
    onDoubleClick() {
      setSize(limits.initial);
    },
  };
}

export interface SplitPaneProps {
  /** The resizable side, on the left. */
  pane: ReactNode;
  /** The rest, which takes the remaining width. */
  children: ReactNode;
  /** Names the handle for screen readers. */
  label?: string;
  /** Widths in pixels. */
  defaultSize?: number;
  minSize?: number;
  maxSize?: number;
  /** Remembers the width in this browser under this key. */
  storageKey?: string;
  /** Hides the pane and its handle. `children` stay mounted, so nothing in them is reset. */
  collapsed?: boolean;
  /**
   * Set `--split-min-content` here (`"[--split-min-content:360px]"`) to change the width the
   * content always keeps. The default is 320px.
   */
  className?: string;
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
  label = "Resize sidebar",
  defaultSize = 264,
  minSize = 200,
  maxSize = 440,
  storageKey,
  collapsed = false,
  className,
}: SplitPaneProps) {
  const limits: Limits = { min: minSize, max: maxSize, initial: defaultSize };
  const { size, dragging, ...handlers } = useResize(limits, storageKey);
  return (
    <div className={cx("flex h-full min-h-0 min-w-0", dragging && "select-none", className)}>
      {!collapsed && (
        <>
          <div
            style={{ width: size }}
            className="h-full max-w-[calc(100%-var(--split-min-content,320px))] min-h-0 shrink-0"
          >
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
        </>
      )}
      <div className="h-full min-h-0 min-w-0 flex-1">{children}</div>
    </div>
  );
}
