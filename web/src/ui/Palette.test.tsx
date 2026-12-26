import { act, render, screen } from "@testing-library/react";
import { useRef, useState, type ReactNode } from "react";
import { expect, it } from "vitest";

import { Dialog } from "./Dialog";
import { Palette } from "./Palette";

const nothing = () => undefined;

function Finder({ open, onOpenChange }: { open: boolean; onOpenChange: (open: boolean) => void }) {
  const [text, setText] = useState("");
  return (
    <Palette<string>
      open={open}
      onOpenChange={onOpenChange}
      label="Find a page"
      placeholder="Find a page"
      text={text}
      onTextChange={setText}
      groups={[{ id: "pages", label: "Pages", rows: ["Budget", "Recipes"] }]}
      rowKey={(row) => row}
      renderRow={(row) => row}
      selected="Budget"
      onSelect={nothing}
      onMove={nothing}
      onEnter={nothing}
      onChoose={nothing}
    />
  );
}

/** A screen with a heading that can be given focus, as the one of a screen arrived at is. */
function Screen({ children }: { children?: ReactNode }) {
  const [open, setOpen] = useState(true);
  const heading = useRef<HTMLHeadingElement>(null);
  return (
    <>
      <h1 ref={heading} tabIndex={-1}>
        Family
      </h1>
      <button type="button" onClick={() => setOpen(true)}>
        Search
      </button>
      <Finder open={open} onOpenChange={setOpen} />
      {children}
    </>
  );
}

const box = () => screen.findByRole("combobox", { name: "Find a page" });
const heading = () => screen.getByRole("heading", { level: 1, hidden: true });

it("has the focus in its box as soon as it is drawn", async () => {
  render(<Screen />);
  expect(screen.getByRole("combobox", { name: "Find a page" })).toHaveFocus();
  expect(await box()).toHaveFocus();
});

it("keeps the focus when the screen behind it asks for it", async () => {
  render(<Screen />);
  const field = await box();
  act(() => heading().focus());
  expect(field).toHaveFocus();
});

it("gives the focus back to its close button, if that is what had it", async () => {
  render(<Screen />);
  await box();
  const close = screen.getByRole("button", { name: /Close|Esc/ });
  act(() => close.focus());
  act(() => heading().focus());
  expect(close).toHaveFocus();
});

it("lets a dialog that opens above it take the focus", async () => {
  render(
    <Screen>
      <Dialog open onOpenChange={nothing} title="Sign in again">
        <input aria-label="Password" />
      </Dialog>
    </Screen>,
  );
  // Each of the two hides the other from a screen reader; here they are only told apart.
  const password = await screen.findByRole("textbox", { name: "Password", hidden: true });
  const field = screen.getByRole("combobox", { name: "Find a page", hidden: true });
  act(() => field.focus());
  act(() => password.focus());
  expect(password).toHaveFocus();
});

it("lets the focus go once it is closed", async () => {
  function Closed() {
    const [open, setOpen] = useState(true);
    return (
      <>
        <h1 tabIndex={-1}>Family</h1>
        <button type="button" onClick={() => setOpen(false)}>
          Put away
        </button>
        <Finder open={open} onOpenChange={setOpen} />
      </>
    );
  }
  render(<Closed />);
  await box();
  act(() => screen.getByRole("button", { name: "Put away", hidden: true }).click());
  act(() => heading().focus());
  expect(heading()).toHaveFocus();
});
