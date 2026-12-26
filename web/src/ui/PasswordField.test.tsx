import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { PasswordField } from "./PasswordField";

describe("PasswordField", () => {
  it("hides what is typed until asked to show it", async () => {
    const user = userEvent.setup();
    render(<PasswordField label="Password" autoComplete="current-password" name="password" />);
    const input = screen.getByLabelText("Password");
    await user.type(input, "hunter2");
    expect(input).toHaveAttribute("type", "password");
    expect(input).toHaveAttribute("autocomplete", "current-password");

    const toggle = screen.getByRole("button", { name: "Show password" });
    expect(toggle).toHaveAttribute("aria-pressed", "false");
    await user.click(toggle);
    expect(input).toHaveAttribute("type", "text");
    expect(input).toHaveValue("hunter2");
    expect(toggle).toHaveAttribute("aria-pressed", "true");

    await user.click(toggle);
    expect(input).toHaveAttribute("type", "password");
  });

  it("does not submit the form when it shows the password", async () => {
    const user = userEvent.setup();
    let submitted = false;
    render(
      <form onSubmit={() => (submitted = true)}>
        <PasswordField label="Password" autoComplete="new-password" />
      </form>,
    );
    await user.click(screen.getByRole("button", { name: "Show password" }));
    expect(submitted).toBe(false);
  });

  it("is described by its error, as every field is", () => {
    render(
      <PasswordField label="Password" autoComplete="new-password" error="Use 10 characters." />,
    );
    const input = screen.getByLabelText("Password");
    expect(input).toBeInvalid();
    expect(input).toHaveAccessibleDescription("Use 10 characters.");
  });
});
