import type { ReactNode } from "react";

import { Toaster } from "./Toast";
import { TooltipProvider } from "./TooltipProvider";

/** Mount once around the app: it shares the tooltip delay and renders the toasts. */
export function UiProvider({ children }: { children: ReactNode }) {
  return (
    <TooltipProvider>
      {children}
      <Toaster />
    </TooltipProvider>
  );
}
