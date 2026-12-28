import { Toast as BaseToast } from "@base-ui/react/toast";
import { X } from "lucide-react";

import { buttonBase } from "./Button";
import { cx } from "./cx";
import { Icon } from "./Icon";
import { statusTones, type StatusTone } from "./tones";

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

/** A toast is drawn like any other state; "success" is its word for `ok`. */
const statusOf: Record<ToastTone, StatusTone> = {
  neutral: "neutral",
  success: "ok",
  danger: "danger",
};

function toTone(type: string | undefined): ToastTone {
  return type === "success" || type === "danger" ? type : "neutral";
}

/** One manager for the app, so code outside React (the API error table) can raise a toast too. */
const manager = BaseToast.createToastManager();

/** Shows a toast and returns its id. A `danger` toast interrupts screen readers; others wait. */
export function showToast({ title, description, tone = "neutral", action, timeout }: ToastOptions) {
  // The action is the answer to the toast: it runs once, and the toast closes. The toast takes
  // a moment to leave, and a second click in that moment must not undo twice.
  let answered = false;
  const runAction = () => {
    if (answered) return;
    answered = true;
    action?.onClick();
    manager.close(id);
  };
  const id = manager.add({
    title,
    description,
    type: tone,
    timeout,
    priority: tone === "danger" ? "high" : "low",
    ...(action && { actionProps: { children: action.label, onClick: runAction } }),
  });
  return id;
}

/** Dismisses one toast, or all of them when no id is given. */
export function dismissToast(id?: string): void {
  manager.close(id);
}

function ToastList() {
  const { toasts } = BaseToast.useToastManager();
  return toasts.map((toast) => {
    const { icon, ink } = statusTones[statusOf[toTone(toast.type)]];
    return (
      <BaseToast.Root
        key={toast.id}
        toast={toast}
        swipeDirection={["right", "down"]}
        className="pointer-events-auto w-full translate-x-(--toast-swipe-movement-x) translate-y-(--toast-swipe-movement-y) rounded-md border border-line bg-surface text-sm text-ink shadow-md transition-[opacity,translate] duration-(--dur-base) data-starting-style:translate-y-3 data-starting-style:opacity-0 data-ending-style:opacity-0 data-limited:hidden"
      >
        <BaseToast.Content className="flex items-start gap-2.5 py-2.5 pr-2 pl-3">
          <Icon icon={icon} className={cx("mt-0.5", ink)} />
          <div className="min-w-0 flex-1 py-px">
            <BaseToast.Title className="font-medium" />
            <BaseToast.Description className="mt-0.5 text-ink-muted" />
          </div>
          <BaseToast.Action
            className={cx(buttonBase, "h-6 px-2 text-xs text-accent-text hover:bg-hover")}
          />
          <BaseToast.Close
            aria-label="Dismiss"
            className={cx(buttonBase, "size-6 text-ink-muted hover:bg-hover hover:text-ink")}
          >
            <Icon icon={X} size="sm" />
          </BaseToast.Close>
        </BaseToast.Content>
      </BaseToast.Root>
    );
  });
}

/**
 * Renders the toasts. Mount it once, near the root (`UiProvider` does). Toasts sit at the bottom
 * right, or across the bottom on a narrow screen. F6 moves focus into the region.
 */
export function Toaster() {
  return (
    <BaseToast.Provider toastManager={manager} limit={3} timeout={5000}>
      <BaseToast.Portal>
        <BaseToast.Viewport className="pointer-events-none fixed inset-x-2 bottom-[max(0.5rem,var(--safe-bottom))] z-(--layer-toast) flex flex-col-reverse gap-2 outline-none shell:inset-x-auto shell:right-[max(1rem,var(--safe-right))] shell:bottom-[max(1rem,var(--safe-bottom))] shell:w-[22.5rem]">
          <ToastList />
        </BaseToast.Viewport>
      </BaseToast.Portal>
    </BaseToast.Provider>
  );
}
