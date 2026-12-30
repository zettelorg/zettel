/** The one place that hands an address to the system: its browser, or its mail program. */
import { shell } from "electron";

import type { ExternalLink } from "../shared/links.ts";

import type { Asked, Inputs } from "./inputs.ts";
import { complain } from "./safely.ts";

/**
 * Opens a link outside the app for something in a window: only for a press of a person on the page of that
 * window, which this one then uses up, and only for who may use it (`inputs.ts`).
 */
export function openFor(inputs: Inputs, link: ExternalLink, asked: Asked): void {
  if (inputs.lets(link, asked)) openOutside(link);
}

/**
 * Opens a link outside the app. It takes only what `ExternalLink.read` has checked. `failed` is for whoever
 * waits for what comes of it.
 */
export function openOutside(link: ExternalLink, failed: () => void = () => undefined): void {
  shell.openExternal(link.href).catch((error: unknown) => {
    complain("a link could not be opened outside", error);
    failed();
  });
}
