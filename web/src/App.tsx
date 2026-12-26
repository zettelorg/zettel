import { RouterProvider } from "@tanstack/react-router";
import { useEffect } from "react";

import { Providers } from "./app/providers";
import type { AppRouter } from "./app/router";
import { watchPerson } from "./app/session";

export function App({ router }: { router: AppRouter }) {
  useEffect(watchPerson, []);
  return (
    <Providers>
      <RouterProvider router={router} />
    </Providers>
  );
}
