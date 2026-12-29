import { act, createEvent, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { expect, it, vi } from "vitest";

import { Dialog } from "./Dialog";
import { Palette } from "./Palette";

const nothing = () => undefined;

interface FinderProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onEnter?: () => void;
}

function Finder({ open, onOpenChange, onEnter = nothing }: FinderProps) {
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
      onEnter={onEnter}
      onChoose={nothing}
    />
  );
}

/** A screen with a heading that can be given focus, as the one of a screen arrived at is. */
function Screen({ children, opened = true }: { children?: ReactNode; opened?: boolean }) {
  const [open, setOpen] = useState(opened);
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

it("gives the focus back to what had it when it is put away", async () => {
  const user = userEvent.setup();
  render(<Screen opened={false} />);
  const search = screen.getByRole("button", { name: "Search" });
  await user.click(search);
  expect(await box()).toHaveFocus();
  await user.keyboard("{Escape}");
  await waitFor(() => expect(search).toHaveFocus());
});

it("gives it back to a heading itself, and not to what can be tabbed to inside it", async () => {
  function Titled() {
    const [open, setOpen] = useState(false);
    useEffect(() => {
      const onKey = (event: KeyboardEvent) => {
        if (event.ctrlKey) setOpen(true);
      };
      window.addEventListener("keydown", onKey);
      return () => window.removeEventListener("keydown", onKey);
    }, []);
    return (
      <>
        <h1 tabIndex={-1}>
          <input aria-label="Title" />
        </h1>
        <Finder open={open} onOpenChange={setOpen} />
      </>
    );
  }
  const user = userEvent.setup();
  render(<Titled />);
  act(() => heading().focus());
  await user.keyboard("{Control>}k{/Control}");
  expect(await box()).toHaveFocus();
  await user.keyboard("{Escape}");
  await waitFor(() => expect(heading()).toHaveFocus());
});

it("leaves the focus to whatever took it while the palette went", async () => {
  function Leading() {
    const [open, setOpen] = useState(false);
    const [chosen, setChosen] = useState(false);
    // As the screen that a chosen row leads to: it takes the focus before the palette is gone.
    useLayoutEffect(() => {
      if (chosen) heading().focus();
    }, [chosen]);
    return (
      <>
        <h1 tabIndex={-1}>Family</h1>
        <button type="button" onClick={() => setOpen(true)}>
          Search
        </button>
        <Finder
          open={open}
          onOpenChange={setOpen}
          onEnter={() => {
            setOpen(false);
            setChosen(true);
          }}
        />
      </>
    );
  }
  const user = userEvent.setup();
  render(<Leading />);
  await user.click(screen.getByRole("button", { name: "Search" }));
  await box();
  await user.keyboard("{Enter}");
  await waitFor(() => expect(screen.queryByRole("combobox")).not.toBeInTheDocument());
  expect(heading()).toHaveFocus();
});

it("keeps the focus in its box when a press lands on nothing to press", async () => {
  render(<Screen />);
  await box();
  // A press that is not prevented moves the focus to what it landed on, or to nothing.
  expect(fireEvent.mouseDown(screen.getByText("Pages"))).toBe(false);
  expect(fireEvent.mouseDown(screen.getByRole("listbox"))).toBe(false);
  expect(fireEvent.mouseDown(screen.getByRole("button", { name: /Close|Esc/ }))).toBe(true);
  expect(fireEvent.mouseDown(await box())).toBe(true);
});

it("lets Tab go around: from its last stop to its first, and back", async () => {
  const user = userEvent.setup();
  render(<Screen />);
  const field = await box();
  const close = screen.getByRole("button", { name: /Close|Esc/ });
  await user.tab();
  expect(close).toHaveFocus();
  await user.tab();
  await waitFor(() => expect(field).toHaveFocus());
  await user.tab({ shift: true });
  await waitFor(() => expect(close).toHaveFocus());
});

it("makes no stop of the list on the way through with Tab", async () => {
  render(<Screen />);
  await box();
  // A browser stops at whatever scrolls, unless it is told not to.
  expect(screen.getByRole("listbox").parentElement).toHaveAttribute("tabindex", "-1");
});

it("leaves to an input method the keys it takes, and the one that ends a composition", async () => {
  const entered = vi.fn();
  function Composing() {
    const [open, setOpen] = useState(true);
    return <Finder open={open} onOpenChange={setOpen} onEnter={entered} />;
  }
  render(<Composing />);
  const field = await box();
  /** The event as if it happened so many ms after the page began. */
  const at = <Happened extends Event>(ms: number, event: Happened): Happened => {
    Object.defineProperty(event, "timeStamp", { value: ms });
    return event;
  };
  fireEvent.keyDown(field, { key: "Process", code: "Enter" });
  fireEvent.keyDown(field, { key: "Enter", isComposing: true });
  fireEvent(field, at(5000, createEvent.compositionEnd(field)));
  // Safari: after the composition has ended, and not composing any more.
  fireEvent(field, at(5001, createEvent.keyDown(field, { key: "Enter" })));
  expect(entered).not.toHaveBeenCalled();
  // A moment later it is the person's own key again.
  fireEvent(field, at(5150, createEvent.keyDown(field, { key: "Enter" })));
  expect(entered).toHaveBeenCalledOnce();
});

/** A palette with what its owner can put between the box and the list, and rows of two kinds. */
function Filtered({
  onChoose,
  onEscape,
}: {
  onChoose: (row: string) => void;
  onEscape: () => boolean;
}) {
  const [open, setOpen] = useState(true);
  const [text, setText] = useState("");
  const [pressed, setPressed] = useState(0);
  const [composing, setComposing] = useState("no");
  return (
    <Palette<string>
      open={open}
      onOpenChange={setOpen}
      label="Find a page"
      placeholder="Find a page"
      text={text}
      onTextChange={setText}
      groups={[{ id: "pages", label: "Pages", rows: ["Budget", "Old answer"] }]}
      rowKey={(row) => row}
      rowHref={(row) => `/p/${row}`}
      renderRow={(row) => row}
      rowDimmed={(row) => row === "Old answer"}
      selected="Old answer"
      onSelect={nothing}
      onMove={nothing}
      onEnter={nothing}
      onChoose={onChoose}
      onComposing={(now) => setComposing(now ? "yes" : "done")}
      onEscape={onEscape}
      below={
        <button type="button" onClick={() => setPressed(pressed + 1)}>
          Tag filter, pressed {pressed} times
        </button>
      }
      note={<p>Composing: {composing}</p>}
    />
  );
}

it("shows a row that is off among others, and neither selects nor opens it", async () => {
  const chosen = vi.fn();
  const user = userEvent.setup();
  render(<Filtered onChoose={chosen} onEscape={() => false} />);
  await box();
  const old = screen.getByRole("option", { name: "Old answer" });
  expect(old).toHaveAttribute("aria-disabled", "true");
  expect(old).toHaveAttribute("aria-selected", "false");
  expect(screen.getByRole("option", { name: "Budget" })).not.toHaveAttribute("aria-disabled");
  await user.click(old);
  // Not with Ctrl either, which would let the browser follow the link.
  fireEvent.click(old, { ctrlKey: true });
  expect(chosen).not.toHaveBeenCalled();
  await user.click(screen.getByRole("option", { name: "Budget" }));
  expect(chosen).toHaveBeenCalledExactlyOnceWith("Budget");
});

it("gives the focus back to its box after a press on a button of its own, by key too", async () => {
  const user = userEvent.setup();
  render(<Filtered onChoose={nothing} onEscape={() => false} />);
  const field = await box();
  const filter = screen.getByRole("button", { name: /^Tag filter/ });
  await user.click(filter);
  expect(field).toHaveFocus();
  act(() => filter.focus());
  await user.keyboard("{Enter}");
  expect(filter).toHaveTextContent("pressed 2 times");
  expect(field).toHaveFocus();
});

it("lets its owner take something back with Escape first, then empties the box, then closes", async () => {
  const user = userEvent.setup();
  let filters = 1;
  const onEscape = () => {
    const had = filters > 0;
    filters = 0;
    return had;
  };
  render(<Filtered onChoose={nothing} onEscape={onEscape} />);
  await box();
  // The owner's own goes first, and what was typed stays.
  await user.keyboard("x{Escape}");
  expect(filters).toBe(0);
  expect(await box()).toHaveValue("x");
  await user.keyboard("{Escape}");
  expect(await box()).toHaveValue("");
  await user.keyboard("{Escape}");
  await waitFor(() => expect(screen.queryByRole("combobox")).not.toBeInTheDocument());
});

it("says when an input method begins a word, and when it has finished one", async () => {
  render(<Filtered onChoose={nothing} onEscape={() => false} />);
  const field = await box();
  fireEvent.compositionStart(field);
  expect(screen.getByText("Composing: yes")).toBeInTheDocument();
  fireEvent.compositionEnd(field);
  expect(screen.getByText("Composing: done")).toBeInTheDocument();
});
