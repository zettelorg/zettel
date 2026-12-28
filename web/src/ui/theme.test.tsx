import { act, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { setMediaQuery } from "../test/dom";
import {
  readThemePreference,
  setThemePreference,
  startThemeSync,
  THEME_STORAGE_KEY,
  useTheme,
} from "./theme";

const DARK = "(prefers-color-scheme: dark)";

function Probe() {
  const { preference, resolved } = useTheme();
  return <output>{`${preference}/${resolved}`}</output>;
}

function shownTheme() {
  return document.documentElement.dataset["theme"];
}

describe("theme", () => {
  it("follows the system until the user chooses", () => {
    const stop = startThemeSync();
    render(<Probe />);
    expect(screen.getByRole("status")).toHaveTextContent("system/light");
    expect(shownTheme()).toBe("light");

    act(() => {
      setMediaQuery(DARK, true);
    });

    expect(screen.getByRole("status")).toHaveTextContent("system/dark");
    expect(shownTheme()).toBe("dark");
    stop();
  });

  it("keeps the user's choice over the system's, and saves it", () => {
    const stop = startThemeSync();
    render(<Probe />);

    act(() => {
      setThemePreference("dark");
    });
    expect(screen.getByRole("status")).toHaveTextContent("dark/dark");
    expect(window.localStorage.getItem(THEME_STORAGE_KEY)).toBe("dark");

    act(() => {
      setMediaQuery(DARK, true);
      setThemePreference("light");
    });
    expect(screen.getByRole("status")).toHaveTextContent("light/light");
    expect(shownTheme()).toBe("light");
    stop();
  });

  it("gives the bar that the system draws above the page the colour of the page", () => {
    const bar = document.createElement("meta");
    bar.name = "theme-color";
    document.head.append(bar);
    const stop = startThemeSync();
    expect(bar.content).toBe("#ffffff");
    setThemePreference("dark");
    expect(bar.content).toBe("#1c1b1a");
    act(() => {
      setMediaQuery(DARK, true);
      setThemePreference("system");
    });
    expect(bar.content).toBe("#1c1b1a");
    stop();
    bar.remove();
  });

  it("forgets the choice when set back to system", () => {
    setThemePreference("dark");
    setMediaQuery(DARK, false);

    setThemePreference("system");

    expect(window.localStorage.getItem(THEME_STORAGE_KEY)).toBeNull();
    expect(shownTheme()).toBe("light");
  });

  it("picks up a choice saved in another tab", () => {
    const stop = startThemeSync();
    render(<Probe />);

    act(() => {
      window.localStorage.setItem(THEME_STORAGE_KEY, "dark");
      window.dispatchEvent(new StorageEvent("storage", { key: THEME_STORAGE_KEY }));
    });

    expect(screen.getByRole("status")).toHaveTextContent("dark/dark");
    stop();
  });

  it("reads anything else in storage as system", () => {
    window.localStorage.setItem(THEME_STORAGE_KEY, "sepia");
    expect(readThemePreference()).toBe("system");
  });

  it("keeps a choice for the page when storage is blocked", () => {
    const blocked = () => {
      throw new DOMException("blocked", "SecurityError");
    };
    vi.spyOn(Storage.prototype, "getItem").mockImplementation(blocked);
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(blocked);
    vi.spyOn(Storage.prototype, "removeItem").mockImplementation(blocked);
    const stop = startThemeSync();
    render(<Probe />);
    expect(screen.getByRole("status")).toHaveTextContent("system/light");

    act(() => {
      setThemePreference("dark");
    });
    expect(readThemePreference()).toBe("dark");
    expect(screen.getByRole("status")).toHaveTextContent("dark/dark");
    expect(shownTheme()).toBe("dark");

    // The choice outlives a change of the system's theme, which re-reads it.
    act(() => {
      setMediaQuery(DARK, false);
    });
    expect(screen.getByRole("status")).toHaveTextContent("dark/dark");

    act(() => {
      setThemePreference("system");
    });
    expect(screen.getByRole("status")).toHaveTextContent("system/light");

    // Once storage works again it is the truth, and nothing is left over from before.
    stop();
    vi.restoreAllMocks();
    setThemePreference("system");
    window.localStorage.setItem(THEME_STORAGE_KEY, "dark");
    expect(readThemePreference()).toBe("dark");
  });

  it("keeps the choice in memory when only saving fails", () => {
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new DOMException("full", "QuotaExceededError");
    });

    setThemePreference("dark");

    expect(readThemePreference()).toBe("dark");
    expect(shownTheme()).toBe("dark");
    vi.restoreAllMocks();
    setThemePreference("system");
  });

  it("stops following once sync is stopped", () => {
    const stop = startThemeSync();
    stop();

    setMediaQuery(DARK, true);

    expect(shownTheme()).toBe("light");
  });
});
