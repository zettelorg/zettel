import { Tooltip as BaseTooltip } from "@base-ui/react/tooltip";
import type { ReactNode } from "react";

/**
 * Shares one hover delay between the tooltips under it: once one is open, the next is instant.
 *
 * In a module of its own, apart from `Tooltip`: the app is wrapped in this before anything is shown,
 * and a tooltip, with all it needs to find its place, is only fetched with a screen that has one.
 */
export function TooltipProvider({ children }: { children: ReactNode }) {
  return (
    <BaseTooltip.Provider delay={500} closeDelay={0} timeout={400}>
      {children}
    </BaseTooltip.Provider>
  );
}
