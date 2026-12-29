/** The one place that hands an address to the system: its browser, or its mail program. */
import { shell } from "electron";

import type { ExternalLink } from "../shared/links.ts";

import { complain } from "./safely.ts";

/** Opens a link outside the app. It takes only what `ExternalLink.read` has checked. */
export function openOutside(link: ExternalLink): void {
  shell.openExternal(link.href).catch((error: unknown) => {
    complain("a link could not be opened outside", error);
  });
}
