import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it } from "vitest";

import { CUT_OFF, Player, UNPLAYED } from "./Player";

const film = () => screen.queryByLabelText("Trip.mp4");

/** The element stops with an error, as a browser tells it. */
function fail(code: number): void {
  const element = film();
  if (!element) throw new Error("There is no player");
  Object.defineProperty(element, "error", { value: { code } });
  fireEvent.error(element);
}

it("says that a file could not be played, which can be the file or the connection, and tries again when asked", async () => {
  render(<Player kind="video" src="/trip" name="Trip.mp4" />);
  fail(4);
  expect(screen.getByRole("status")).toHaveTextContent(UNPLAYED);
  await userEvent.click(screen.getByRole("button", { name: "Try again" }));
  expect(film()).toHaveAttribute("src", "/trip");
});

it("says that a file was cut off when the connection went, and loads it again when asked", async () => {
  render(<Player kind="video" src="/trip" name="Trip.mp4" />);
  fail(2);
  expect(screen.getByRole("status")).toHaveTextContent(CUT_OFF);
  expect(film()).toBeNull();
  await userEvent.click(screen.getByRole("button", { name: "Try again" }));
  expect(film()).toHaveAttribute("src", "/trip");
});
