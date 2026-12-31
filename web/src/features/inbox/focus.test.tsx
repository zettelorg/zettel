import { render, screen, waitFor } from "@testing-library/react";
import { expect, it } from "vitest";

import { useFocusKept } from "./focus";

function List({ rows }: { rows: readonly string[] }) {
  return (
    <div ref={useFocusKept()}>
      <ul>
        {rows.map((row) => (
          <li key={row}>
            <button type="button">{row}</button>
          </li>
        ))}
      </ul>
    </div>
  );
}

const button = (name: string) => screen.getByRole("button", { name });

it("goes on to the row that stands in the place of the one that was taken away", async () => {
  const { rerender } = render(<List rows={["a", "b", "c"]} />);
  button("b").focus();
  rerender(<List rows={["a", "c"]} />);
  await waitFor(() => expect(button("c")).toHaveFocus());
});

it("counts the rows as they are by then: one that has come above it changes nothing", async () => {
  const { rerender } = render(<List rows={["a", "b", "c"]} />);
  button("a").focus();
  rerender(<List rows={["new", "a", "b", "c"]} />);
  await Promise.resolve();
  expect(button("a")).toHaveFocus();
  rerender(<List rows={["new", "b", "c"]} />);
  await waitFor(() => expect(button("b")).toHaveFocus());
});

it("takes the focus back from nobody who has pressed on an empty place", async () => {
  const { rerender } = render(<List rows={["a", "b"]} />);
  button("a").focus();
  button("a").blur();
  await Promise.resolve();
  rerender(<List rows={["new", "b"]} />);
  await Promise.resolve();
  expect(document.body).toHaveFocus();
});
