import { expect, it } from "vitest";

import { captureCommand, clickShows, keysFor, keysInMenu, keysShown, stateAfter } from "./keys.ts";

it("takes keys that type no character on the system", () => {
  expect(keysFor("darwin")).toBe("Control+Alt+N");
  expect(keysShown("darwin")).toBe("Control+Option+N");
  for (const platform of ["linux", "win32"] as const) {
    expect(keysFor(platform)).toBe("Alt+Shift+N");
    expect(keysShown(platform)).toBe(keysFor(platform));
  }
});

it("says that the keys are somebody else's when the system refused them", () => {
  for (const platform of ["linux", "darwin", "win32"] as const) {
    expect(stateAfter(false, { platform, env: {} })).toBe("taken");
  }
  expect(stateAfter(false, { platform: "linux", env: { XDG_SESSION_TYPE: "wayland" } })).toBe(
    "taken",
  );
});

it("says that the keys work where the system's answer means it", () => {
  expect(stateAfter(true, { platform: "darwin", env: {} })).toBe("registered");
  expect(stateAfter(true, { platform: "win32", env: {} })).toBe("registered");
  expect(stateAfter(true, { platform: "linux", env: { XDG_SESSION_TYPE: "x11" } })).toBe(
    "registered",
  );
  expect(stateAfter(true, { platform: "linux", env: { WAYLAND_DISPLAY: "" } })).toBe("registered");
});

it("only says that it asked on Wayland, where the answer is yes either way", () => {
  expect(stateAfter(true, { platform: "linux", env: { XDG_SESSION_TYPE: "wayland" } })).toBe(
    "asked",
  );
  expect(stateAfter(true, { platform: "linux", env: { WAYLAND_DISPLAY: "wayland-0" } })).toBe(
    "asked",
  );
  // The variables of a desktop mean nothing on another system.
  expect(stateAfter(true, { platform: "darwin", env: { XDG_SESSION_TYPE: "wayland" } })).toBe(
    "registered",
  );
});

it("shows the app at a click on the tray icon, but not where the click opens the menu", () => {
  expect(clickShows("linux")).toBe(true);
  expect(clickShows("win32")).toBe(true);
  expect(clickShows("darwin")).toBe(false);
});

it("names the command that opens quick capture as the system finds the program", () => {
  const program = "/opt/Zettel/zettel-desktop";
  expect(captureCommand({ platform: "linux", env: {} }, program)).toBe("zettel-desktop --capture");
  // Started from a program that is an AppImage itself, such as the terminal of an editor: its file is
  // not this app's, and neither is the folder that it is opened in.
  for (const other of [
    { APPIMAGE: "/home/ana/Editor.AppImage" },
    { APPIMAGE: "/home/ana/Editor.AppImage", APPDIR: "/tmp/.mount_Editor" },
    { APPIMAGE: "/home/ana/Editor.AppImage", APPDIR: "/opt/Zettel-other" },
    { APPIMAGE: "/home/ana/Editor.AppImage", APPDIR: "" },
  ]) {
    expect(captureCommand({ platform: "linux", env: other }, program)).toBe(
      "zettel-desktop --capture",
    );
  }
  // An AppImage is run from wherever it lies, and the program inside it is not where a person finds it.
  const image = { APPIMAGE: "/home/ana/Apps/Zettel.AppImage", APPDIR: "/tmp/.mount_Zettel" };
  expect(
    captureCommand({ platform: "linux", env: image }, "/tmp/.mount_Zettel/zettel-desktop"),
  ).toBe('"/home/ana/Apps/Zettel.AppImage" --capture');
  expect(
    captureCommand(
      { platform: "darwin", env: image },
      "/Applications/Zettel.app/Contents/MacOS/Zettel",
    ),
  ).toBe('"/Applications/Zettel.app/Contents/MacOS/Zettel" --capture');
  expect(
    captureCommand({ platform: "win32", env: {} }, "C:\\Programs\\Zettel\\zettel-desktop.exe"),
  ).toBe('"C:\\Programs\\Zettel\\zettel-desktop.exe" --capture');
});

it("names the keys in a menu where the system shows them, and never takes them a second time", () => {
  // A line under the label is drawn on macOS alone.
  expect(keysInMenu("darwin", "Control+Option+N")).toEqual({ sublabel: "Control+Option+N" });
  for (const platform of ["linux", "win32"] as const) {
    expect(keysInMenu(platform, "Alt+Shift+N")).toEqual({
      accelerator: "Alt+Shift+N",
      registerAccelerator: false,
    });
  }
});
