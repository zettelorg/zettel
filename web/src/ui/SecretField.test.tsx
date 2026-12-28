import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { SecretField } from "./SecretField";

describe("SecretField", () => {
  it("hides what is typed in a password field, and asks that nobody keeps it", async () => {
    const user = userEvent.setup();
    render(<SecretField label="Key" />);
    const input = screen.getByLabelText("Key");
    await user.type(input, "sk-made-up");
    expect(input).toHaveAttribute("type", "password");
    expect(input).toHaveAttribute("autocomplete", "off");
    // What the common password managers look for.
    expect(input).toHaveAttribute("data-1p-ignore");
    expect(input).toHaveAttribute("data-lpignore", "true");
    expect(input).toHaveAttribute("data-bwignore");

    const toggle = screen.getByRole("button", { name: "Show it" });
    expect(toggle).toHaveAttribute("aria-pressed", "false");
    await user.click(toggle);
    expect(input).toHaveAttribute("type", "text");
    expect(input).toHaveValue("sk-made-up");
    expect(toggle).toHaveAttribute("aria-pressed", "true");
    await user.click(toggle);
    expect(input).toHaveAttribute("type", "password");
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
