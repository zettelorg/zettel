/**
 * The parts of a browser that jsdom leaves out and the UI uses: media queries, resize observation,
 * pointer capture and element scrolling. `setup.ts` installs them before every test file.
 */

const matching = new Set<string>();
const queryLists = new Map<string, Set<EventTarget>>();
const resizeCallbacks = new Set<() => void>();

function mediaQueryList(query: string): MediaQueryList {
  const target = new EventTarget();
  const lists = queryLists.get(query) ?? new Set<EventTarget>();
  queryLists.set(query, lists.add(target));
  return {
    get matches() {
      return matching.has(query);
    },
    media: query,
    onchange: null,
    addEventListener: target.addEventListener.bind(target),
    removeEventListener: target.removeEventListener.bind(target),
    dispatchEvent: target.dispatchEvent.bind(target),
    addListener: () => undefined,
    removeListener: () => undefined,
  };
}

/** Makes a media query match or not, and tells whoever listens. No query matches by default. */
export function setMediaQuery(query: string, matches: boolean): void {
  if (matches) matching.add(query);
  else matching.delete(query);
  for (const target of queryLists.get(query) ?? []) target.dispatchEvent(new Event("change"));
}

const channels = new Set<BroadcastChannelStub>();

/**
 * Tabs of one browser, all in this window: another `new BroadcastChannel(name)` is another tab.
 * Node's own reaches across test files that run at the same time.
 */
class BroadcastChannelStub extends EventTarget {
  readonly name: string;

  constructor(name: string) {
    super();
    this.name = name;
    channels.add(this);
  }

  postMessage(data: unknown): void {
    for (const other of channels) {
      if (other !== this && other.name === this.name) {
        other.dispatchEvent(new MessageEvent("message", { data }));
      }
    }
  }

  close(): void {
    channels.delete(this);
  }
}

export function resetDom(): void {
  channels.clear();
  matching.clear();
  queryLists.clear();
  resizeCallbacks.clear();
}

class ResizeObserverStub {
  readonly #notify: () => void;

  constructor(callback: ResizeObserverCallback) {
    this.#notify = () => {
      callback([], this);
    };
  }

  observe(): void {
    resizeCallbacks.add(this.#notify);
  }

  unobserve(): void {
    resizeCallbacks.delete(this.#notify);
  }

  disconnect(): void {
    resizeCallbacks.delete(this.#notify);
  }
}

/** Gives an element a height, which jsdom never computes, and reports it as a resize. */
export function setClientHeight(element: Element, height: number): void {
  Object.defineProperty(element, "clientHeight", { configurable: true, value: height });
  for (const notify of resizeCallbacks) notify();
}

/**
 * Makes an element scroll as a browser does: `scrollTop` cannot pass the end of its content,
 * which is as tall as its first child's `style.height` says. jsdom keeps any number it is given,
 * and so hides what happens when the content gets shorter under the scroll position.
 */
export function emulateScrolling(element: HTMLElement): void {
  let wanted = 0;
  const end = () => {
    const content = element.firstElementChild;
    const height = content instanceof HTMLElement ? Number.parseFloat(content.style.height) : 0;
    return Math.max(0, (Number.isFinite(height) ? height : 0) - element.clientHeight);
  };
  Object.defineProperty(element, "scrollTop", {
    configurable: true,
    get: () => Math.min(wanted, end()),
    set: (top: number) => {
      wanted = Math.max(0, top);
    },
  });
}

function scrollTo(this: Element, options: ScrollToOptions): void {
  this.scrollTop = options.top ?? this.scrollTop;
  this.dispatchEvent(new Event("scroll"));
}

/** jsdom lays nothing out. Whatever asks where the caret is gets the corner of the window. */
const nowhere = { top: 0, bottom: 0, left: 0, right: 0, width: 0, height: 0, x: 0, y: 0 };

export function installDom(): void {
  const define = (target: object, name: string, value: unknown) => {
    Object.defineProperty(target, name, { configurable: true, writable: true, value });
  };
  define(window, "matchMedia", mediaQueryList);
  define(globalThis, "ResizeObserver", ResizeObserverStub);
  define(globalThis, "BroadcastChannel", BroadcastChannelStub);
  define(Element.prototype, "scrollTo", scrollTo);
  define(Element.prototype, "scrollIntoView", () => undefined);
  // The router scrolls to the top after a navigation.
  define(window, "scrollTo", () => undefined);
  define(Element.prototype, "setPointerCapture", () => undefined);
  define(Element.prototype, "releasePointerCapture", () => undefined);
  define(Element.prototype, "hasPointerCapture", () => false);
  // A field of text asks where its caret is whenever something is typed into it.
  define(Range.prototype, "getClientRects", () => [nowhere]);
  define(Range.prototype, "getBoundingClientRect", () => nowhere);
  // A press on it asks what is under the pointer.
  define(document, "elementFromPoint", () => null);
}
