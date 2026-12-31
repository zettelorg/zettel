import { lazy, Suspense } from "react";

import type { PagePropertiesProps } from "./page-properties";

const Shown = lazy(async () => ({
  default: (await import("./page-properties")).PageProperties,
}));

/** The properties of a page. Their code is fetched with the first page that is opened, and the page does not wait for it. */
export function PageProperties(props: PagePropertiesProps) {
  return (
    <Suspense>
      <Shown {...props} />
    </Suspense>
  );
}
