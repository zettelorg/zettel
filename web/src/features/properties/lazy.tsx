import { later } from "@/lib/later";
import { Lost } from "@/ui";

import type { PagePropertiesProps } from "./page-properties";

const useShown = later(() => import("./page-properties"));

/** The properties of a page. Their code is fetched with the first page that is opened, and the page does not wait for it. */
export function PageProperties(props: PagePropertiesProps) {
  const code = useShown();
  if (code.is === "here") return <code.parts.PageProperties {...props} />;
  return code.is === "lost" ? <Lost code={code}>The properties could not be loaded.</Lost> : null;
}
