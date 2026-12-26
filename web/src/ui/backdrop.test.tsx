import { render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { describe, expect, it } from "vitest";

import { AlertDialog } from "./AlertDialog";
import { AppShell } from "./AppShell";
import { Dialog } from "./Dialog";
import { Palette } from "./Palette";

/**
 * The shell keeps everything inside the root of its drawer, so Base UI takes every dialog in it
 * for a nested one, and a nested dialog draws no backdrop unless it is told to.
 */
const backdrops = () => document.querySelectorAll(".bg-scrim");

const inShell = (dialog: ReactNode) =>
  render(
    <AppShell sidebar={<p>Pages</p>} topBar={null}>
      {dialog}
    </AppShell>,
  );

describe("a dialog on a screen of the shell", () => {
  it("dims the page behind it", async () => {
    inShell(
      <Dialog open onOpenChange={() => undefined} title="Move the page">
        Where to?
      </Dialog>,
    );
    await screen.findByRole("dialog", { name: "Move the page" });
    expect(backdrops()).toHaveLength(1);
  });

  it("dims it when it asks for a confirmation too", async () => {
    inShell(
      <AlertDialog
        open
        onOpenChange={() => undefined}
        title="Delete the page?"
        description="It cannot be brought back."
        confirmLabel="Delete"
        onConfirm={() => undefined}
      />,
    );
    await screen.findByRole("alertdialog", { name: "Delete the page?" });
    expect(backdrops()).toHaveLength(1);
  });

  it("dims it under the palette", async () => {
    inShell(
      <Palette
        open
        onOpenChange={() => undefined}
        label="Find a page"
        placeholder="Find"
        text=""
        onTextChange={() => undefined}
        groups={[]}
        rowKey={(row: string) => row}
        renderRow={(row) => row}
        selected={null}
        onSelect={() => undefined}
        onMove={() => undefined}
        onEnter={() => undefined}
        onChoose={() => undefined}
      />,
    );
    await screen.findByRole("dialog", { name: "Find a page" });
    expect(backdrops()).toHaveLength(1);
  });
});

it("dims the page once outside the shell as well", async () => {
  render(
    <Dialog open onOpenChange={() => undefined} title="Move the page">
      Where to?
    </Dialog>,
  );
  await screen.findByRole("dialog", { name: "Move the page" });
  expect(backdrops()).toHaveLength(1);
});
