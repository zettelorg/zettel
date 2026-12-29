/** The notifications that pages asked for, and the number on the icon. */
import { app, Notification } from "electron";

import type { Notice, ServerPath } from "../shared/bridge.ts";

import { complain } from "./safely.ts";
import type { Remembered } from "./store.ts";

/** No more than these are shown at once. A page that asks for more takes away its own oldest. */
const AT_ONCE = 16;

const showing = new Map<string, Notification>();

const nameOf = (server: Remembered, tag: string): string => `${server.id.text} ${tag}`;

function drop(name: string): void {
  showing.get(name)?.close();
  showing.delete(name);
}

/** Shows a notification. One with the same tag from the same server replaces the one before it. */
export function showNotice(
  server: Remembered,
  notice: Notice,
  pressed: (at: ServerPath) => void,
): void {
  const name = nameOf(server, notice.tag);
  drop(name);
  const notification = new Notification({ title: notice.title, body: notice.body });
  notification.on("click", () => {
    drop(name);
    pressed(notice.at);
  });
  showing.set(name, notification);
  for (const oldest of [...showing.keys()].slice(0, Math.max(showing.size - AT_ONCE, 0))) {
    drop(oldest);
  }
  try {
    notification.show();
  } catch (error) {
    // A desktop without a place for notifications.
    complain("a notification could not be shown", error);
  }
}

/** Takes away what a server's pages have asked for, when its window is gone. */
export function dropNotices(server: Remembered): void {
  for (const name of [...showing.keys()]) {
    if (name.startsWith(`${server.id.text} `)) drop(name);
  }
}

/** The number on the icon in the dock or the launcher, where the system has such a thing. */
export function showUnread(count: number): void {
  app.setBadgeCount(count);
}
