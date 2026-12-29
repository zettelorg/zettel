import { Toast as BaseToast } from "@base-ui/react/toast";
import { X } from "lucide-react";
import { useEffect } from "react";

import { buttonBase } from "./Button";
import { cx } from "./cx";
import { Icon } from "./Icon";
import { drawToasts, toastManager, type ToastTone } from "./Toast";
import { statusTones, type StatusTone } from "./tones";

/** A toast is drawn like any other state; "success" is its word for `ok`. */
const statusOf: Record<ToastTone, StatusTone> = {
  neutral: "neutral",
  success: "ok",
  danger: "danger",
};

function toTone(type: string | undefined): ToastTone {
  return type === "success" || type === "danger" ? type : "neutral";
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
 * The toasts themselves, with all that they need to be swiped away and to be reached by keyboard.
 * Only `Toaster` shows this, and fetches it beside the first screen: see there.
 */
export function Toasts() {
  // What waited for this is shown now: see `drawToasts` for why in an effect of this component.
  useEffect(drawToasts, []);
  return (
    <BaseToast.Provider toastManager={toastManager} limit={3} timeout={5000}>
      <BaseToast.Portal>
        <BaseToast.Viewport className="pointer-events-none fixed inset-x-2 bottom-[max(0.5rem,var(--safe-bottom))] z-(--layer-toast) flex flex-col-reverse gap-2 outline-none shell:inset-x-auto shell:right-[max(1rem,var(--safe-right))] shell:bottom-[max(1rem,var(--safe-bottom))] shell:w-[22.5rem]">
          <ToastList />
        </BaseToast.Viewport>
      </BaseToast.Portal>
    </BaseToast.Provider>
  );
}
