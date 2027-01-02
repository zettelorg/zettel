import { onTestFinished, vi } from "vitest";

/** In the place of a browser that knows what is near the screen: the test says so. jsdom draws nothing, and knows nothing. */
export function holdNear() {
  const watchers = new Map<Element, (isNear: boolean) => void>();
  class Observer {
    private readonly tell: IntersectionObserverCallback;
    constructor(tell: IntersectionObserverCallback) {
      this.tell = tell;
    }
    observe(target: Element): void {
      watchers.set(target, (isIntersecting) => {
        const entry: Partial<IntersectionObserverEntry> = { target, isIntersecting };
        Reflect.apply(this.tell, undefined, [[entry], this]);
      });
    }
    unobserve(target: Element): void {
      watchers.delete(target);
    }
    disconnect(): void {
      watchers.clear();
    }
  }
  vi.stubGlobal("IntersectionObserver", Observer);
  onTestFinished(() => {
    vi.unstubAllGlobals();
  });
  return {
    isWatched: (element: Element): boolean => watchers.has(element),
    say: (element: Element, isNear: boolean): void => watchers.get(element)?.(isNear),
  };
}
