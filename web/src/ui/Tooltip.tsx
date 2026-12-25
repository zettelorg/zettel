import { Tooltip as BaseTooltip } from "@base-ui/react/tooltip";
import type { ReactElement, ReactNode } from "react";

import type { PopupAlign, PopupSide } from "./recipes";

export interface TooltipProps {
  /** A few words. A tooltip never holds the only copy of something the user needs. */
  content: ReactNode;
  /** A key combination shown after the text: "Ctrl K". */
  shortcut?: string;
  /** The element the tooltip describes. It must be focusable, so keyboard users get it too. */
  children: ReactElement;
  side?: PopupSide;
  align?: PopupAlign;
  defaultOpen?: boolean;
}

/** A label shown on hover and on keyboard focus. Escape hides it. */
export function Tooltip({
  content,
  shortcut,
  children,
  side = "bottom",
  align = "center",
  defaultOpen = false,
}: TooltipProps) {
  return (
    <BaseTooltip.Root defaultOpen={defaultOpen}>
      <BaseTooltip.Trigger render={children} />
      <BaseTooltip.Portal>
        <BaseTooltip.Positioner side={side} align={align} sideOffset={6} className="z-50">
          <BaseTooltip.Popup className="flex origin-(--transform-origin) items-center gap-2 rounded-sm bg-ink px-2 py-1 text-xs font-medium text-canvas shadow-md transition-[opacity,scale] duration-(--dur-fast) data-starting-style:scale-[0.96] data-starting-style:opacity-0 data-ending-style:opacity-0">
            {content}
            {shortcut !== undefined && (
              <span className="font-mono text-2xs opacity-70">{shortcut}</span>
            )}
          </BaseTooltip.Popup>
        </BaseTooltip.Positioner>
      </BaseTooltip.Portal>
    </BaseTooltip.Root>
  );
}

/** Shares one hover delay between the tooltips under it: once one is open, the next is instant. */
export function TooltipProvider({ children }: { children: ReactNode }) {
  return (
    <BaseTooltip.Provider delay={500} closeDelay={0} timeout={400}>
      {children}
    </BaseTooltip.Provider>
  );
}
