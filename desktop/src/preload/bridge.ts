/**
 * Runs in the process of a page, before the page, in a world that the page does not share. It gives the
 * page `window.zettelDesktop` if, and only if, the page is the server's own: the top frame of the window, with
 * the origin and an address of the server that the window was opened for (`shared/own.ts`, which the main
 * process asks too). Nothing else of this script reaches the page: no `ipcRenderer`, no Node, no file.
 * Such a page is also the only one that the main process can send on to another page of the server.
 *
 * What a page hands over is read here by the same rules as in the main process, which reads it again and
 * does not rely on this script having been here at all.
 */
import { contextBridge, ipcRenderer } from "electron";

import {
  ARGUMENTS,
  CHANNELS,
  readLink,
  readNotice,
  readUnread,
  ServerPath,
  TO_PAGE,
  type ZettelDesktop,
} from "../shared/bridge.ts";
import { isOwnPage } from "../shared/own.ts";

function given(name: string): string | null {
  const argument = process.argv.find((candidate) => candidate.startsWith(name));
  return argument === undefined ? null : argument.slice(name.length);
}

function bridgeFor(origin: string, version: string): ZettelDesktop {
  return {
    version,
    notify(raw: unknown) {
      const notice = readNotice(raw, origin);
      if (notice === null) return;
      const { title, body, tag, at } = notice;
      ipcRenderer.send(CHANNELS.notify, { title, body, tag, path: at.path });
    },
    setUnread(raw: unknown) {
      const count = readUnread(raw);
      if (count !== null) ipcRenderer.send(CHANNELS.unread, count);
    },
    openExternal(raw: unknown) {
      const link = readLink(raw);
      if (link !== null) ipcRenderer.send(CHANNELS.open, link.href);
    },
  };
}

const origin = given(ARGUMENTS.server);
const version = given(ARGUMENTS.version);
/** This document, as the browser itself has it: `window.origin` is its security origin, not its address. */
const here = {
  top: window.top === window,
  origin: window.origin,
  address: window.location.href,
};

if (origin !== null && version !== null && isOwnPage(here, origin)) {
  contextBridge.exposeInMainWorld("zettelDesktop", bridgeFor(origin, version));
  // A notification of this server was pressed. The page goes there as for a link on it: the shell loads
  // no address that a page gave it, since a request of its own says that a person asked.
  ipcRenderer.on(TO_PAGE.go, (_event, raw: unknown) => {
    const at = ServerPath.read(raw, origin);
    if (at !== null) window.location.assign(at.href);
  });
}
