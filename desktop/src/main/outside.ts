/** The one place that hands an address to the system: its browser, or its mail program. */
import { shell } from "electron";

import type { ExternalLink } from "../shared/links.ts";

import type { Inputs } from "./inputs.ts";
import { complain } from "./safely.ts";

/**
 * Opens a link outside the app for a page: only if somebody has pressed something in its window since the
 * last address went, which this one then uses up (`inputs.ts`).
 */
export function openFor(inputs: Inputs, link: ExternalLink): void {
  if (inputs.take()) openOutside(link);
}

/** Opens a link outside the app. It takes only what `ExternalLink.read` has checked. */
export function openOutside(link: ExternalLink): void {
  shell.openExternal(link.href).catch((error: unknown) => {
    complain("a link could not be opened outside", error);
  });
}
