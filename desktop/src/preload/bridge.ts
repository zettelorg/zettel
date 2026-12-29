/**
 * Runs in the process of a page, before the page, in a world that the page does not share. It gives the
 * page `window.zettelDesktop` if, and only if, the page is the top frame of the window and comes from the
 * server that the window was opened for. Nothing else of this script reaches the page: no `ipcRenderer`, no
 * Node, no file.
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
  type ZettelDesktop,
} from "../shared/bridge.ts";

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
const topFrame = window.top === window;
/** A page of the server itself, and not one that such a page put together (`blob:`), which has its origin too. */
const ofServer = origin !== null && window.location.href.startsWith(`${origin}/`);

if (
  origin !== null &&
  version !== null &&
  topFrame &&
  ofServer &&
  window.location.origin === origin
) {
  contextBridge.exposeInMainWorld("zettelDesktop", bridgeFor(origin, version));
}
