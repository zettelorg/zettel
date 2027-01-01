import { act } from "@testing-library/react";

/**
 * The drag and drop of a browser, for tests: jsdom has none. `vi.mock` puts `fakeAdapter` in the
 * place of the library's element adapter, and `drag(row)` then plays what the library would tell
 * the code: a drag starts on a row, moves over others, and ends in a drop or is given up.
 */

type Data = Record<string | symbol, unknown>;
interface Input {
  clientX: number;
  clientY: number;
}
interface Dragged {
  element: HTMLElement;
  data: Data;
}
interface Moment {
  source: Dragged;
  location: { current: { input: Input; dropTargets: Dragged[] } };
}
interface Draggable {
  element: HTMLElement;
  canDrag?: () => boolean;
  getInitialData?: (moment: { input: Input; element: HTMLElement }) => Data;
}
interface Target {
  element: HTMLElement;
  canDrop?: (moment: { source: Dragged }) => boolean;
  getData?: (moment: { input: Input; element: HTMLElement }) => Data;
}
interface Monitor {
  canMonitor?: (moment: { source: Dragged }) => boolean;
  onDragStart?: (moment: Moment) => void;
  onDrag?: (moment: Moment) => void;
  onDrop?: (moment: Moment) => void;
}

const draggables = new Map<HTMLElement, Draggable>();
const targets = new Map<HTMLElement, Target>();
const monitors = new Set<Monitor>();

function register<Key, Value>(all: Map<Key, Value>, key: Key, value: Value): () => void {
  all.set(key, value);
  return () => {
    if (all.get(key) === value) all.delete(key);
  };
}

/** What stands in for `@atlaskit/pragmatic-drag-and-drop/element/adapter` in a test. */
export const fakeAdapter = {
  draggable: (args: Draggable) => register(draggables, args.element, args),
  dropTargetForElements: (args: Target) => register(targets, args.element, args),
  monitorForElements: (args: Monitor) => {
    monitors.add(args);
    return () => {
      monitors.delete(args);
    };
  },
};

/** Where on a row the pointer is: how far down it, from 0 to 1, and how many pixels in. */
export interface Aim {
  /** 0.1 is its upper edge, 0.5 its middle, 0.9 its lower edge. */
  part: number;
  x?: number;
}

function tell(event: "onDragStart" | "onDrag" | "onDrop", moment: Moment): void {
  act(() => {
    for (const monitor of monitors) {
      if (monitor.canMonitor?.({ source: moment.source }) !== false) monitor[event]?.(moment);
    }
  });
}

/**
 * Starts to drag `row`. `null` when the row does not let itself be dragged. jsdom gives every
 * element a box of no size at the top left, so `part` and `x` are what the code measures.
 */
export function drag(row: HTMLElement) {
  const from = draggables.get(row);
  if (from === undefined || from.canDrag?.() === false) return null;
  const source: Dragged = {
    element: row,
    data: from.getInitialData?.({ input: { clientX: 0, clientY: 0 }, element: row }) ?? {},
  };
  const at = (input: Input, dropTargets: Dragged[]): Moment => ({
    source,
    location: { current: { input, dropTargets } },
  });
  let last = at({ clientX: 0, clientY: 0 }, []);
  tell("onDragStart", last);
  return {
    /** Holds the row over `over`. */
    over(over: HTMLElement, { part, x = 200 }: Aim) {
      const target = targets.get(over);
      const input = { clientX: x, clientY: part };
      const takes = target !== undefined && target.canDrop?.({ source }) !== false;
      const data = takes ? (target.getData?.({ input, element: over }) ?? {}) : null;
      last = at(input, data === null ? [] : [{ element: over, data }]);
      tell("onDrag", last);
    },
    /** Lets go where the row was last held. */
    drop() {
      tell("onDrop", last);
    },
    /** Gives the drag up, as Escape does. */
    cancel() {
      tell("onDrop", at(last.location.current.input, []));
    },
  };
}
