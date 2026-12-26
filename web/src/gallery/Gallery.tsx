import { useState, type ReactNode } from "react";

import {
  Tab,
  TabList,
  TabPanel,
  Tabs,
  themePreferences,
  UiProvider,
  useTheme,
  type ThemePreference,
} from "../ui";
import { setThemePreference } from "../ui/theme";
import { Actions } from "./Actions";
import { Display } from "./Display";
import { EditorDemo } from "./Editor";
import { Forms } from "./Forms";
import { Layout } from "./Layout";
import { Overlays } from "./Overlays";
import { galleryParam } from "./parts";
import { ShellDemo } from "./Shell";
import { Tokens } from "./Tokens";

import "./gallery.css";

const sections: readonly { id: string; label: string; render: () => ReactNode }[] = [
  { id: "actions", label: "Actions", render: () => <Actions /> },
  { id: "forms", label: "Forms", render: () => <Forms /> },
  { id: "overlays", label: "Overlays", render: () => <Overlays /> },
  { id: "display", label: "Display", render: () => <Display /> },
  { id: "layout", label: "Layout", render: () => <Layout /> },
  { id: "tokens", label: "Tokens", render: () => <Tokens /> },
];

const themeLabels: Record<ThemePreference, string> = {
  system: "System",
  light: "Light",
  dark: "Dark",
};

/** `?theme=dark` picks the theme, for a screenshot. Like the switch, it is saved. */
const askedTheme = themePreferences.find((candidate) => candidate === galleryParam("theme"));
if (askedTheme !== undefined) setThemePreference(askedTheme);

function initialSection(): string {
  const asked = galleryParam("section");
  return sections.some((section) => section.id === asked) && asked !== null ? asked : "actions";
}

function ThemeSwitch() {
  const { preference, setPreference } = useTheme();
  return (
    <Tabs
      variant="pill"
      value={preference}
      onValueChange={(value) => {
        const next = themePreferences.find((candidate) => candidate === value);
        if (next !== undefined) setPreference(next);
      }}
    >
      <TabList aria-label="Theme">
        {themePreferences.map((option) => (
          <Tab key={option} value={option}>
            {themeLabels[option]}
          </Tab>
        ))}
      </TabList>
    </Tabs>
  );
}

/**
 * Every primitive in every state, for development only: `main.tsx` loads this page at
 * `/__gallery` when Vite serves the app, and a production build leaves it out.
 */
export function Gallery() {
  const [section, setSection] = useState(initialSection);
  // The editor alone, on a document of its own.
  if (galleryParam("view") === "editor") {
    return (
      <UiProvider>
        <EditorDemo />
      </UiProvider>
    );
  }
  // The shell alone, filling the window, to see it at a real width.
  if (galleryParam("view") === "shell") {
    return (
      <UiProvider>
        <ShellDemo />
      </UiProvider>
    );
  }
  return (
    <UiProvider>
      <div className="h-full overflow-y-auto">
        <div className="mx-auto max-w-[62rem] px-4 pt-8 pb-24 shell:px-8">
          <header className="flex flex-wrap items-end justify-between gap-x-6 gap-y-3">
            <div>
              <h1 className="text-h1 leading-tight font-bold tracking-title">Zettel UI</h1>
              <p className="mt-1 text-sm text-ink-muted">
                The primitives in <code className="font-mono text-xs">src/ui</code>, in every state.
              </p>
            </div>
            <ThemeSwitch />
          </header>
          <Tabs
            value={section}
            onValueChange={(value) => {
              if (typeof value === "string") setSection(value);
            }}
            className="mt-6"
          >
            <TabList aria-label="Sections">
              {sections.map(({ id, label }) => (
                <Tab key={id} value={id}>
                  {label}
                </Tab>
              ))}
            </TabList>
            {sections.map(({ id, label, render }) => (
              <TabPanel key={id} value={id} className="pt-8">
                <h2 className="sr-only">{label}</h2>
                {render()}
              </TabPanel>
            ))}
          </Tabs>
        </div>
      </div>
    </UiProvider>
  );
}
