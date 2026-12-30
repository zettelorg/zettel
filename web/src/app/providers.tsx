import { QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";

import { whenUnkept } from "@/lib/drafts";
import { showToast, UiProvider } from "@/ui";

import { queryClient } from "./query-client";

whenUnkept(() => {
  showToast({
    title: "This browser cannot keep what you type",
    description:
      "Its storage is full or turned off. What is not saved yet is only in this tab: save it or copy it before you reload or close the tab.",
    tone: "danger",
    timeout: 0,
  });
});

/** What every screen needs around it: the query cache, tooltips and toasts. */
export function Providers({ children }: { children: ReactNode }) {
  return (
    <QueryClientProvider client={queryClient}>
      <UiProvider>{children}</UiProvider>
    </QueryClientProvider>
  );
}
