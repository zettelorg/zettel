import { render, screen } from "@testing-library/react";
import { expect, it } from "vitest";

import { Callout } from "./Callout";

it("is a note with its title as its name, which does not interrupt", () => {
  render(
    <Callout tone="warn" title="Copy this link now">
      It is not shown again.
    </Callout>,
  );
  const note = screen.getByRole("note", { name: "Copy this link now" });
  expect(note).toHaveTextContent("It is not shown again.");
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
});

it("needs no title", () => {
  render(<Callout>Invites stop working when their creator leaves.</Callout>);
  expect(screen.getByRole("note")).toHaveTextContent(/stop working/);
});
