/**
 * Every message from a page to the main process arrives here, and nowhere else.
 *
 * Before anything is done with one, two questions are answered from what Electron itself says about the
 * sender, never from what the message says: is it the page of the window and not a frame in it, and is that
 * page, right now, the server's own by its origin and its address (`shared/own.ts`). Then what was sent is read with the rules of
 * `shared/bridge.ts`, and what does not pass is dropped without an answer.
 */
import { ipcMain, type IpcMainEvent, type IpcMainInvokeEvent } from "electron";

import { CHANNELS, readLink, readNotice, readUnread, type Notice } from "../shared/bridge.ts";
import { PICKER_CHANNELS, PICKER_PAGE, type ZettelPicker } from "../shared/picker.ts";

import { openFor } from "./outside.ts";
import { safely } from "./safely.ts";
import { pickerPage, serverPage, toldOf, windowPage, type Sender } from "./sender.ts";
import { whatIs, type ServerWindow } from "./windows.ts";

/** Who sent a message, as Electron reports it. */
function senderOf({ sender, senderFrame }: IpcMainEvent | IpcMainInvokeEvent): Sender {
  return { window: whatIs(sender), frame: senderFrame === null ? null : toldOf(senderFrame) };
}

/** What the shell does when a page of a server asks. */
export interface ForPages {
  notify(from: ServerWindow, notice: Notice): void;
  setUnread(from: ServerWindow, count: number): void;
}

export function listenToPages(shell: ForPages): void {
  ipcMain.on(
    CHANNELS.notify,
    safely("a notification", (event, sent: unknown) => {
      const from = serverPage(senderOf(event));
      const notice = from === null ? null : readNotice(sent, from.server.address.origin);
      if (from !== null && notice !== null) shell.notify(from, notice);
    }),
  );
  ipcMain.on(
    CHANNELS.unread,
    safely("an unread count", (event, sent: unknown) => {
      const from = serverPage(senderOf(event));
      const count = readUnread(sent);
      if (from !== null && count !== null) shell.setUnread(from, count);
    }),
  );
  ipcMain.on(
    CHANNELS.open,
    safely("a link", (event, sent: unknown) => {
      const from = serverPage(senderOf(event));
      const link = readLink(sent);
      if (from !== null && link !== null) openFor(from.inputs, link, "page");
    }),
  );
  // Not the page's asking: the script before the page of a window says what a person pressed on it. A
  // frame's word for that is not taken, and a link that is none is a press on something else.
  ipcMain.on(
    CHANNELS.pressed,
    safely("a press", (event, sent: unknown) => {
      windowPage(senderOf(event))?.inputs.onPage(readLink(sent));
    }),
  );
  ipcMain.on(
    CHANNELS.tookBack,
    safely("a press that was taken back", (event) => {
      windowPage(senderOf(event))?.inputs.tookBack();
    }),
  );
}

const asText = (sent: unknown): string => (typeof sent === "string" ? sent : "");

export function listenToPicker(picker: ZettelPicker): void {
  const answer = (channel: string, run: (sent: unknown) => Promise<unknown>): void => {
    ipcMain.handle(channel, async (event, sent: unknown) => {
      if (!pickerPage(senderOf(event), PICKER_PAGE)) throw new Error("refused");
      return run(sent);
    });
  };
  answer(PICKER_CHANNELS.status, () => picker.status());
  answer(PICKER_CHANNELS.servers, () => picker.servers());
  answer(PICKER_CHANNELS.check, (sent) => picker.check(asText(sent)));
  answer(PICKER_CHANNELS.remember, (sent) => picker.remember(asText(sent)));
  answer(PICKER_CHANNELS.open, (sent) => picker.open(asText(sent)));
  answer(PICKER_CHANNELS.forget, (sent) => picker.forget(asText(sent)));
  answer(PICKER_CHANNELS.showReleases, () => picker.showReleases());
}
