/** The menus: of the app, of its icon in the tray, and the one under the right mouse button. */
import {
  app,
  Menu,
  nativeImage,
  Tray,
  type ContextMenuParams,
  type MenuItemConstructorOptions,
  type WebContents,
} from "electron";

import { clickShows, keysInMenu } from "./keys.ts";
import { complain, safely } from "./safely.ts";
import { ICONS } from "./windows.ts";

/** What a person can ask for from a menu. */
export interface Asks {
  readonly show: () => void;
  readonly capture: () => void;
  readonly chooseServer: () => void;
  readonly showReleases: () => void;
  readonly quit: () => void;
}

/** What the menus say about the app right now. */
export interface Facts {
  /** The address of the chosen server, or `null` if there is none. */
  readonly server: string | null;
  readonly unread: number;
  /** The keys of the shortcut, if the system took them. */
  readonly captureKeys: string | null;
}

function captureItem(asks: Asks, facts: Facts): MenuItemConstructorOptions {
  const item: MenuItemConstructorOptions = {
    label: "Quick capture",
    enabled: facts.server !== null,
    click: safely("quick capture", asks.capture),
  };
  // Only shown beside the item: the system has the keys already, or does not give them.
  if (facts.captureKeys === null) return item;
  return { ...item, ...keysInMenu(process.platform, facts.captureKeys) };
}

function serverItems(asks: Asks, facts: Facts): MenuItemConstructorOptions[] {
  return [
    { label: facts.server ?? "No server chosen", enabled: false },
    { label: "Choose a server…", click: safely("choosing a server", asks.chooseServer) },
  ];
}

function aboutItems(asks: Asks): MenuItemConstructorOptions[] {
  return [
    { label: `Version ${app.getVersion()}`, enabled: false },
    { label: "Look for a newer version…", click: safely("the releases", asks.showReleases) },
  ];
}

const LINE: MenuItemConstructorOptions = { type: "separator" };

export function setAppMenu(asks: Asks, facts: Facts): void {
  const quit: MenuItemConstructorOptions = {
    label: "Quit Zettel",
    accelerator: "CommandOrControl+Q",
    click: safely("quitting", asks.quit),
  };
  const zettel: MenuItemConstructorOptions = {
    label: "Zettel",
    submenu: [
      ...aboutItems(asks),
      LINE,
      captureItem(asks, facts),
      LINE,
      ...serverItems(asks, facts),
      LINE,
      ...(process.platform === "darwin"
        ? [{ role: "hide" } as const, { role: "hideOthers" } as const, LINE]
        : []),
      quit,
    ],
  };
  Menu.setApplicationMenu(
    Menu.buildFromTemplate([
      zettel,
      { role: "editMenu" },
      {
        label: "View",
        submenu: [
          { role: "reload" },
          LINE,
          { role: "resetZoom" },
          { role: "zoomIn" },
          { role: "zoomOut" },
          LINE,
          { role: "togglefullscreen" },
        ],
      },
      { role: "windowMenu" },
    ]),
  );
}

let tray: Tray | null = null;

function tooltip(facts: Facts): string {
  if (facts.server === null) return "Zettel";
  return facts.unread === 0
    ? `Zettel: ${facts.server}`
    : `Zettel: ${facts.server} (${facts.unread} unread)`;
}

/** Puts the icon in the tray, or brings it up to date. A desktop without a tray has none. */
export function setTray(asks: Asks, facts: Facts): void {
  try {
    if (tray === null) {
      const icon = nativeImage.createFromPath(ICONS.tray);
      icon.setTemplateImage(process.platform === "darwin");
      tray = new Tray(icon);
      if (clickShows(process.platform)) tray.on("click", safely("the tray icon", asks.show));
    }
    tray.setToolTip(tooltip(facts));
    tray.setContextMenu(
      Menu.buildFromTemplate([
        { label: "Open Zettel", click: safely("opening", asks.show) },
        captureItem(asks, facts),
        LINE,
        ...serverItems(asks, facts),
        LINE,
        ...aboutItems(asks),
        LINE,
        { label: "Quit Zettel", click: safely("quitting", asks.quit) },
      ]),
    );
  } catch (error) {
    complain("the tray icon could not be shown", error);
  }
}

function textItems(params: ContextMenuParams): MenuItemConstructorOptions[] {
  const { canCut, canCopy, canPaste, canSelectAll } = params.editFlags;
  if (params.isEditable) {
    return [
      { role: "cut", enabled: canCut },
      { role: "copy", enabled: canCopy },
      { role: "paste", enabled: canPaste },
      LINE,
      { role: "selectAll", enabled: canSelectAll },
    ];
  }
  return params.selectionText.trim() === "" ? [] : [{ role: "copy", enabled: canCopy }];
}

/**
 * The menu under the right mouse button. Electron has none of its own, and without it nobody can paste
 * with the mouse. A word that the system's own check marks gets what the check suggests.
 */
export function showContextMenu(contents: WebContents, params: ContextMenuParams): void {
  const suggestions: MenuItemConstructorOptions[] = params.dictionarySuggestions.map((word) => ({
    label: word,
    click: () => {
      contents.replaceMisspelling(word);
    },
  }));
  const items = [...suggestions, ...(suggestions.length > 0 ? [LINE] : []), ...textItems(params)];
  if (items.length > 0) Menu.buildFromTemplate(items).popup();
}
