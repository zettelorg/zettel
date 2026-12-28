import { useSyncExternalStore } from "react";

/** What the user chose. `system` follows the operating system and is the default. */
export type ThemePreference = "light" | "dark" | "system";
/** What is on screen. */
export type ResolvedTheme = "light" | "dark";

export const themePreferences = [
  "system",
  "light",
  "dark",
] as const satisfies readonly ThemePreference[];

/**
 * Where the choice is kept, per browser. The script in index.html reads the same key before the
 * first paint, so a reload never flashes the other theme; `tooling/theme.test.ts` keeps the two in
 * step.
 */
export const THEME_STORAGE_KEY = "zettel.theme";
const DARK_QUERY = "(prefers-color-scheme: dark)";

const stored: Record<string, ThemePreference> = { light: "light", dark: "dark" };

/**
 * The choice, kept here while it could not be saved: storage is blocked in some private windows
 * and embedded pages. It then lasts until the page is reloaded.
 */
let unsaved: ThemePreference | null = null;

/** The user's choice. Anything else in storage, and blocked storage with no choice, mean `system`. */
export function readThemePreference(): ThemePreference {
  if (unsaved !== null) return unsaved;
  try {
    return stored[window.localStorage.getItem(THEME_STORAGE_KEY) ?? ""] ?? "system";
  } catch {
    return "system";
  }
}

export function resolveTheme(preference: ThemePreference): ResolvedTheme {
  if (preference !== "system") return preference;
  return window.matchMedia(DARK_QUERY).matches ? "dark" : "light";
}

/**
 * The colour of the page in each theme, `--canvas` in tokens.css, for the bar that the system
 * draws above the page: the status bar of a phone, the title bar of the installed app.
 */
const PAGE_COLOURS = {
  light: "#ffffff",
  dark: "#1c1b1a",
} as const satisfies Record<ResolvedTheme, string>;

const listeners = new Set<() => void>();

function apply(): void {
  const theme = resolveTheme(readThemePreference());
  document.documentElement.dataset["theme"] = theme;
  document.querySelector('meta[name="theme-color"]')?.setAttribute("content", PAGE_COLOURS[theme]);
  for (const notify of listeners) notify();
}

/**
 * Saves the choice for this browser and applies it at once, in every open tab. Where storage is
 * blocked the choice still holds, for this page.
 */
export function setThemePreference(preference: ThemePreference): void {
  try {
    if (preference === "system") window.localStorage.removeItem(THEME_STORAGE_KEY);
    else window.localStorage.setItem(THEME_STORAGE_KEY, preference);
    unsaved = null;
  } catch {
    unsaved = preference;
  }
  apply();
}

function subscribe(notify: () => void): () => void {
  listeners.add(notify);
  return () => {
    listeners.delete(notify);
  };
}

/**
 * Keeps the page on the right theme after load: when the system switches, and when another tab
 * saves a choice. Call it once at startup. It returns a function that stops it.
 */
export function startThemeSync(): () => void {
  const system = window.matchMedia(DARK_QUERY);
  system.addEventListener("change", apply);
  window.addEventListener("storage", apply);
  apply();
  return () => {
    system.removeEventListener("change", apply);
    window.removeEventListener("storage", apply);
  };
}

export interface Theme {
  preference: ThemePreference;
  resolved: ResolvedTheme;
  setPreference: (preference: ThemePreference) => void;
}

/** The theme, for a settings control or for a component that draws differently in the dark. */
export function useTheme(): Theme {
  const preference = useSyncExternalStore(subscribe, readThemePreference);
  const resolved = useSyncExternalStore(subscribe, () => resolveTheme(readThemePreference()));
  return { preference, resolved, setPreference: setThemePreference };
}
