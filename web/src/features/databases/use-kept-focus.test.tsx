import { act, render, screen } from "@testing-library/react";
import { useEffect, useRef, useState } from "react";
import { createPortal, flushSync } from "react-dom";
import { expect, it } from "vitest";

import { useKeptFocus } from "./use-kept-focus";

/** A cell with a field beside it, which goes as soon as the browser says that it loses the keyboard. */
function Cell() {
  const box = useRef<HTMLDivElement>(null);
  const field = useRef<HTMLInputElement>(null);
  const [isOpen, setOpen] = useState(true);
  const kept = useKeptFocus(box, (_, here) => here.querySelector("button"));
  useEffect(() => {
    const close = () => flushSync(() => setOpen(false));
    const input = field.current;
    input?.addEventListener("focusout", close);
    return () => input?.removeEventListener("focusout", close);
  }, []);
  return (
    <>
      <div ref={box} {...kept}>
        <button type="button">Cell</button>
        {isOpen && createPortal(<input ref={field} aria-label="Field" />, document.body)}
      </div>
      <button type="button" onClick={() => setOpen(false)}>
        Close
      </button>
      <input aria-label="Elsewhere" />
    </>
  );
}

it("gives the keyboard back to the cell when its field is taken away", () => {
  render(<Cell />);
  act(() => screen.getByRole("textbox", { name: "Field" }).focus());
  act(() => screen.getByRole("button", { name: "Close" }).click());
  expect(screen.getByRole("button", { name: "Cell" })).toHaveFocus();
});

it("leaves it to what somebody has pressed, also when the field goes in the middle of that", () => {
  render(<Cell />);
  act(() => screen.getByRole("textbox", { name: "Field" }).focus());
  const taken: EventTarget[] = [];
  const cell = screen.getByRole("button", { name: "Cell" });
  cell.addEventListener("focus", () => taken.push(cell));
  act(() => screen.getByRole("textbox", { name: "Elsewhere" }).focus());
  expect(taken).toEqual([]);
  expect(screen.getByRole("textbox", { name: "Elsewhere" })).toHaveFocus();
});
