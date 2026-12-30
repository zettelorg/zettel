/**
 * Sends the page of a server on to another of its pages, for the shell: when a notification is pressed.
 *
 * The shell loads no address that a page gave it. A page that the shell loads is asked for as by the
 * person, by an address of their own, and the server gives such a request what it gives no link. So the
 * page that is there is asked to go itself (`preload/bridge.ts`), as for a link on it, and the request says
 * so. If the window does not show the server's own page, nothing goes anywhere.
 *
 * The same after a sign-in in the browser of the system: the page is loaded anew then, also where it is.
 */
import type { WebFrameMain } from "electron";

import { TO_PAGE, type ServerPath } from "../shared/bridge.ts";
import { isOwnPage } from "../shared/own.ts";

import type { ServerAddress } from "./server.ts";
import { toldOf, type Frame } from "./sender.ts";

/** The page of a window: what the browser says of it, and the way to the script that runs before it. */
export type Page = Frame & Pick<WebFrameMain, "send">;

export function goWithin(page: Page, server: ServerAddress, at: ServerPath): void {
  if (page.url !== at.href) goAnew(page, server, at);
}

/** The same, also for a page that is there already: it is loaded once more. */
export function goAnew(page: Page, server: ServerAddress, at: ServerPath): void {
  if (isOwnPage(toldOf(page), server.origin)) page.send(TO_PAGE.go, at.path);
}
