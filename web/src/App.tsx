import { RouterProvider } from "@tanstack/react-router";

import { Providers } from "./app/providers";
import type { AppRouter } from "./app/router";

export function App({ router }: { router: AppRouter }) {
  return (
    <Providers>
      <RouterProvider router={router} />
    </Providers>
  );
}
