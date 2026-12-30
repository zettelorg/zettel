import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";

import { listenForSwitcherKey, quickOpen } from "@/lib/quick-open";
import { testId } from "@/test/ids";

import { RenameField } from "./RenameField";
import { keepTitle, keptTitle, type UnsavedTitle } from "./unsaved-titles";

const page = testId("PageId", 1);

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
      <RenameField page={page} title="Plan" onDone={() => undefined} />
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

/** Opens the field for a page that is called `title` by now, and tells what comes of it. */
function open(title = "Plan") {
  const done = vi.fn<(renamed: UnsavedTitle | null) => void>();
  const view = render(<RenameField page={page} title={title} onDone={done} />);
  return {
    user: userEvent.setup(),
    field: screen.getByRole("textbox", { name: "Title of the page" }),
    done,
    close: view.unmount,
  };
}

it("holds what was typed before and never saved, also after a reload", async () => {
  const first = open();
  await first.user.keyboard("Plan B");
  expect(first.field).toHaveValue("Plan B");
  first.close();
  expect(keptTitle(page)).toEqual({ title: "Plan B", known: ["Plan"] });
  const again = open();
  expect(again.field).toHaveValue("Plan B");
  await again.user.keyboard("{Escape}");
  // Given up: it does not come back.
  expect(again.done).toHaveBeenCalledExactlyOnceWith(null);
  expect(keptTitle(page)).toBeNull();
});

it("leaves it to the page to ask when somebody else has named the page since", async () => {
  keepTitle(page, { title: "Plan B", known: ["Plan"] });
  const { user, field, done } = open("Roadmap");
  expect(field).toHaveValue("Roadmap");
  await user.keyboard("{Escape}");
  expect(done).toHaveBeenCalledExactlyOnceWith(null);
  expect(keptTitle(page)).toEqual({ title: "Plan B", known: ["Plan"] });
});

it("gives out what it may replace: the title as it was, and those that were known before", async () => {
  keepTitle(page, { title: "Plan B", known: ["Pla", "Plan"] });
  const { user, field, done } = open("Plan");
  expect(field).toHaveValue("Plan B");
  await user.keyboard("{Enter}");
  expect(done).toHaveBeenCalledExactlyOnceWith({ title: "Plan B", known: ["Pla", "Plan"] });
});

it("still knows the title of the server when it opens over one that is on its way", async () => {
  keepTitle(page, { title: "Plan B", known: ["Plan"] });
  const { user, done } = open("Plan B");
  await user.keyboard("Plan C{Enter}");
  expect(done).toHaveBeenCalledExactlyOnceWith({ title: "Plan C", known: ["Plan", "Plan B"] });
  expect(keptTitle(page)).toEqual({ title: "Plan C", known: ["Plan", "Plan B"] });
});
