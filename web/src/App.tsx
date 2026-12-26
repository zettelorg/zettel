import { RouterProvider } from "@tanstack/react-router";
import { useEffect } from "react";

import { diskOwner } from "./app/erase";
import { Providers } from "./app/providers";
import type { AppRouter } from "./app/router";
import { watchPerson } from "./app/session";
import { listenForSwitcherKey } from "./lib/quick-open";

export function App({ router }: { router: AppRouter }) {
  useEffect(watchPerson, []);
  // From the first code that runs: the key may come before the switcher's own code is there.
  // Where the browser is nobody's, the key stays the browser's.
  useEffect(() => listenForSwitcherKey(() => diskOwner() !== null), []);
  return (
    <Providers>
      <RouterProvider router={router} />
    </Providers>
  );
}
