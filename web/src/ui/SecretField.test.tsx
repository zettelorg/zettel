import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { SecretField } from "./SecretField";

describe("SecretField", () => {
  it("hides what is typed, and is no field that a browser keeps passwords of", async () => {
    const user = userEvent.setup();
    render(<SecretField label="Key" />);
    const input = screen.getByLabelText("Key");
    await user.type(input, "sk-made-up");
    expect(input).toHaveAttribute("type", "text");
    expect(input).toHaveAttribute("data-masked");
    expect(input).toHaveAttribute("autocomplete", "off");

    const toggle = screen.getByRole("button", { name: "Show it" });
    await user.click(toggle);
    expect(input).not.toHaveAttribute("data-masked");
    expect(input).toHaveValue("sk-made-up");
    expect(toggle).toHaveAttribute("aria-pressed", "true");
    await user.click(toggle);
    expect(input).toHaveAttribute("data-masked");
  });

  it("does not submit the form when it shows the secret", async () => {
    const user = userEvent.setup();
    let submitted = false;
    render(
      <form onSubmit={() => (submitted = true)}>
        <SecretField label="Key" />
      </form>,
    );
    await user.click(screen.getByRole("button", { name: "Show it" }));
    expect(submitted).toBe(false);
  });
});
