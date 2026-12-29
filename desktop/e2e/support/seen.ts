/** What a test says of the windows of an app when it did not find what it looked for. */
import type { ElectronApplication } from "@playwright/test";

/**
 * Each window of the app as the main process has it: whether it is on the screen, its title, the address
 * that it was sent to, and whether a page came of that. The last two differ for a load that failed. The app
 * goes on naming the address that was asked for, while the window shows the browser's own page for an
 * error, which the tool of the test sees as `chrome-error://…`. That page has no origin, and a page that
 * came from an address has the origin of it.
 */
export function windowsOf(app: ElectronApplication): Promise<string[]> {
  return app.evaluate(({ BrowserWindow }) =>
    BrowserWindow.getAllWindows().map((window) => {
      const { webContents } = window;
      const came =
        webContents.mainFrame.origin === "null" ? ", of which no page came (it has no origin)" : "";
      const still = webContents.isLoading() ? ", and is still loading" : "";
      const where = `${window.isVisible() ? "shown" : "hidden"} "${window.getTitle()}"`;
      return `${where} at ${webContents.getURL()}${came}${still}`;
    }),
  );
}
