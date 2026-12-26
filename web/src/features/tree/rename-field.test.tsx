import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";

import { listenForSwitcherKey, quickOpen } from "@/lib/quick-open";

import { RenameField } from "./RenameField";

afterEach(() => {
  quickOpen.close();
});

it("keeps its keys from the tree around it, but for the key of the quick switcher", async () => {
  const user = userEvent.setup();
  const around = vi.fn();
  const stop = listenForSwitcherKey(() => true);
  render(
    // The tree, which acts on the keys that reach it.
    <div
      role="tree"
      aria-label="Pages"
      tabIndex={0}
      onKeyDown={(event) => {
        around(event.key);
      }}
    >
      <RenameField title="Plan" onDone={() => undefined} />
    </div>,
  );
  const field = screen.getByRole("textbox", { name: "Title of the page" });
  field.focus();
  await user.keyboard("x{ArrowDown}{Delete}");
  expect(around).not.toHaveBeenCalled();
  expect(quickOpen.get().open).toBe(false);

  await user.keyboard("{Control>}k{/Control}");
  stop();
  expect(quickOpen.get().open).toBe(true);
});
