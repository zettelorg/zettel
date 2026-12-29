/**
 * Runs before the screen that chooses a server, which is a page of the app itself. It gives that screen
 * `window.zettelPicker`: questions to the main process, which answers them only to this screen.
 */
import { contextBridge, ipcRenderer } from "electron";

import { PICKER_CHANNELS, PICKER_PAGE, type ZettelPicker } from "../shared/picker.ts";

const picker: ZettelPicker = {
  status: () => ipcRenderer.invoke(PICKER_CHANNELS.status),
  servers: () => ipcRenderer.invoke(PICKER_CHANNELS.servers),
  check: (address) => ipcRenderer.invoke(PICKER_CHANNELS.check, address),
  remember: (ticket) => ipcRenderer.invoke(PICKER_CHANNELS.remember, ticket),
  open: (id) => ipcRenderer.invoke(PICKER_CHANNELS.open, id),
  forget: (id) => ipcRenderer.invoke(PICKER_CHANNELS.forget, id),
  showReleases: () => ipcRenderer.invoke(PICKER_CHANNELS.showReleases),
};

if (window.top === window && window.location.href === PICKER_PAGE) {
  contextBridge.exposeInMainWorld("zettelPicker", picker);
}
