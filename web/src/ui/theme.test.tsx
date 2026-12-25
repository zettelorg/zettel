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

  it("still switches when storage is blocked", () => {
    vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => {
      throw new DOMException("blocked", "SecurityError");
    });
    vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new DOMException("blocked", "SecurityError");
    });

    setThemePreference("dark");

    expect(readThemePreference()).toBe("system");
    expect(shownTheme()).toBe("dark");
  });

  it("stops following once sync is stopped", () => {
    const stop = startThemeSync();
    stop();

    setMediaQuery(DARK, true);

    expect(shownTheme()).toBe("light");
  });
});
