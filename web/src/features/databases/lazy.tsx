import { lazy, Suspense } from "react";

import type { DatabaseViewProps } from "./database-view";

const Shown = lazy(async () => ({ default: (await import("./database-view")).DatabaseView }));

/** A database on its page. Its code is fetched when the first one is opened. */
export function DatabaseView(props: DatabaseViewProps) {
  return (
    <Suspense>
      <Shown {...props} />
    </Suspense>
  );
}
