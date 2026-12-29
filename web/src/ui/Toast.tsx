import { Toast as BaseToast } from "@base-ui/react/toast";
import { useEffect, useSyncExternalStore } from "react";

import { fetched } from "@/lib/fetched-code";

import type * as Drawn from "./Toasts";

export type ToastTone = "neutral" | "success" | "danger";

export interface ToastOptions {
  /** What happened, in a few words: "Page moved to Trash". */
  title: string;
  description?: string;
  tone?: ToastTone;
  /** One action, such as Undo. Its label must make sense without the title. It runs once, then the toast closes. */
  action?: { label: string; onClick: () => void };
  /** Milliseconds before it leaves by itself. `0` keeps it until dismissed. Default 5000. */
  timeout?: number;
}

/** One manager for the app, so code outside React (the API error table) can raise a toast too. */
export const toastManager = BaseToast.createToastManager();

type Raised = Parameters<typeof toastManager.add>[0];

/**
 * Whether the toasts are drawn yet. What draws them (`Toasts`) is a file of its own, which no
 * first screen waits for. A toast that is raised before that has come waits here, and its time on
 * the screen begins when it is shown.
 */
let toasts: { are: "coming"; waiting: Map<string, Raised> } | { are: "drawn" } = {
  are: "coming",
  waiting: new Map(),
};

const fetchToasts = fetched(() => import("./Toasts"));
let fetching: Promise<void> | null = null;
let Toasts: typeof Drawn.Toasts | null = null;
const listeners = new Set<() => void>();

/** Fetches what draws the toasts, once. If it cannot be fetched, the next toast asks again. */
function fetchOnce(): void {
  fetching ??= fetchToasts().then(
    (code) => {
      Toasts = code.Toasts;
      for (const notify of listeners) notify();
    },
    () => {
      fetching = null;
    },
  );
}

function subscribe(notify: () => void): () => void {
  listeners.add(notify);
  return () => {
    listeners.delete(notify);
  };
}

/**
 * For `Toasts` alone, in an effect of its own: that runs after the effect of the provider inside
 * it, which is where the manager gets its listener. Shows what has waited, in the order in which it
 * was raised, and from then on every toast at once. Returns what ends that.
 */
export function drawToasts(): () => void {
  const waited = toasts.are === "coming" ? [...toasts.waiting.values()] : [];
  toasts = { are: "drawn" };
  for (const toast of waited) toastManager.add(toast);
  return () => {
    toasts = { are: "coming", waiting: new Map() };
  };
}

let raised = 0;

/** Shows a toast and returns its id. A `danger` toast interrupts screen readers; others wait. */
export function showToast({ title, description, tone = "neutral", action, timeout }: ToastOptions) {
  raised += 1;
  const id = `toast-${raised}`;
  // The action is the answer to the toast: it runs once, and the toast closes. The toast takes
  // a moment to leave, and a second click in that moment must not undo twice.
  let answered = false;
  const runAction = () => {
    if (answered) return;
    answered = true;
    action?.onClick();
    toastManager.close(id);
  };
  const toast: Raised = {
    id,
    title,
    description,
    type: tone,
    timeout,
    priority: tone === "danger" ? "high" : "low",
    ...(action && { actionProps: { children: action.label, onClick: runAction } }),
  };
  if (toasts.are === "drawn") {
    toastManager.add(toast);
  } else {
    toasts.waiting.set(id, toast);
    fetchOnce();
  }
  return id;
}

/** Dismisses one toast, or all of them when no id is given. */
export function dismissToast(id?: string): void {
  if (toasts.are === "drawn") toastManager.close(id);
  else if (id === undefined) toasts.waiting.clear();
  else toasts.waiting.delete(id);
}

/**
 * Renders the toasts. Mount it once, near the root (`UiProvider` does). Toasts sit at the bottom
 * right, or across the bottom on a narrow screen. F6 moves focus into the region.
 *
 * It fetches what draws them as soon as it is mounted, beside the code of the first screen.
 */
export function Toaster() {
  const drawn = useSyncExternalStore(subscribe, () => Toasts !== null);
  useEffect(fetchOnce, []);
  return drawn && Toasts !== null ? <Toasts /> : null;
}
