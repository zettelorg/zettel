import { useSyncExternalStore } from "react";

/** What a browser sends when it can install the app. Those built on Chromium do, others do not. */
interface InstallOffer extends Event {
  /** Asks the person in the browser's own dialog. An offer can ask once. */
  prompt: () => Promise<unknown>;
}

declare global {
  interface WindowEventMap {
    beforeinstallprompt: InstallOffer;
  }
}

let offer: InstallOffer | null = null;
const listeners = new Set<() => void>();

function keep(next: InstallOffer | null): void {
  offer = next;
  for (const notify of listeners) notify();
}

/**
 * Keeps the browser's offer to install Zettel until somebody asks for it in the settings of their
 * account. The offer comes once, soon after the page has loaded, so this is called at startup. The
 * browser then shows no banner of its own.
 */
export function keepInstallOffer(): void {
  window.addEventListener("beforeinstallprompt", (event) => {
    event.preventDefault();
    keep(event);
  });
  window.addEventListener("appinstalled", () => {
    keep(null);
  });
}

/** Asks the person whether to install, in the browser's own dialog. The offer is used up by it. */
export function install(): void {
  const asked = offer;
  keep(null);
  // Whatever they answer, and if the browser has changed its mind: a new offer comes if there is one.
  void asked?.prompt().catch(() => undefined);
}

function subscribe(notify: () => void): () => void {
  listeners.add(notify);
  return () => {
    listeners.delete(notify);
  };
}

/** Whether the browser has offered to install Zettel, so that a button can do it. */
export function useInstallOffer(): boolean {
  return useSyncExternalStore(subscribe, () => offer !== null);
}
