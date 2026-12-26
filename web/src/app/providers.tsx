import { QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";

import { UiProvider } from "@/ui";

import { queryClient } from "./query-client";

/** What every screen needs around it: the query cache, tooltips and toasts. */
export function Providers({ children }: { children: ReactNode }) {
  return (
    <QueryClientProvider client={queryClient}>
      <UiProvider>{children}</UiProvider>
    </QueryClientProvider>
  );
}
