import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";

import { Select } from "./Select";

type Access = "full" | "edit" | "comment" | "view" | "none";

const levels = [
  { value: "full", label: "Full access" },
  { value: "edit", label: "Can edit" },
  { value: "comment", label: "Can comment" },
  { value: "view", label: "Can view" },
  { value: "none", label: "No access", disabled: true },
] as const;

function AccessSelect({
  onChange,
  disabled,
}: {
  onChange?: (value: Access) => void;
  disabled?: boolean;
}) {
  const [value, setValue] = useState<Access>("edit");
  return (
    <Select
      label="Access"
      options={levels}
      value={value}
      disabled={disabled ?? false}
      onValueChange={(next) => {
        setValue(next);
        onChange?.(next);
      }}
    />
  );
}

function trigger() {
  return screen.getByRole("combobox", { name: "Access" });
}

async function openSelect() {
  const user = userEvent.setup();
  await user.tab();
  expect(trigger()).toHaveFocus();
  await user.keyboard("{Enter}");
  await screen.findByRole("listbox");
  return user;
}

describe("Select", () => {
  it("is named by its label and shows the chosen option's text", () => {
    render(<AccessSelect />);
    expect(trigger()).toHaveTextContent("Can edit");
  });

  it("shows its placeholder while nothing is chosen", () => {
    render(<Select label="Role" options={levels} placeholder="Choose a role" />);
    expect(screen.getByRole("combobox", { name: "Role" })).toHaveTextContent("Choose a role");
  });

  it("opens from the keyboard on the chosen option and picks another with the arrows", async () => {
    const onChange = vi.fn();
    render(<AccessSelect onChange={onChange} />);
    const user = await openSelect();
    expect(screen.getByRole("option", { name: "Can edit" })).toHaveAttribute(
      "aria-selected",
      "true",
    );

    await user.keyboard("{ArrowDown}{Enter}");

    expect(onChange).toHaveBeenCalledExactlyOnceWith("comment");
    await waitFor(() => {
      expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
    });
    expect(trigger()).toHaveTextContent("Can comment");
    await waitFor(() => {
      expect(trigger()).toHaveFocus();
    });
  });

  it("jumps to an option when its first letter is typed", async () => {
    const onChange = vi.fn();
    render(<AccessSelect onChange={onChange} />);
    const user = await openSelect();

    await user.keyboard("f{Enter}");

    expect(onChange).toHaveBeenCalledExactlyOnceWith("full");
  });

  it("does not choose a disabled option", async () => {
    const onChange = vi.fn();
    render(<AccessSelect onChange={onChange} />);
    const user = await openSelect();
    const none = screen.getByRole("option", { name: "No access" });
    expect(none).toHaveAttribute("aria-disabled", "true");

    await user.click(none);

    expect(onChange).not.toHaveBeenCalled();
    expect(trigger()).toHaveTextContent("Can edit");
  });

  it("closes on Escape and keeps the value", async () => {
    const onChange = vi.fn();
    render(<AccessSelect onChange={onChange} />);
    const user = await openSelect();

    await user.keyboard("{ArrowDown}{Escape}");

    await waitFor(() => {
      expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
    });
    expect(onChange).not.toHaveBeenCalled();
    expect(trigger()).toHaveTextContent("Can edit");
  });

  it("reads its description and its error like a text field", () => {
    const { container, rerender } = render(
      <Select label="Role" options={levels} description="For people added later." />,
    );
    const role = screen.getByRole("combobox", { name: "Role" });
    expect(role).toHaveAccessibleDescription("For people added later.");
    expect(role).not.toHaveAttribute("aria-invalid", "true");

    rerender(
      <Select
        label="Role"
        options={levels}
        description="For people added later."
        error="Choose a role."
      />,
    );

    expect(role).toHaveAttribute("aria-invalid", "true");
    expect(role).toHaveAccessibleDescription("For people added later. Choose a role.");
    expect(container.querySelector("[aria-live='polite']")).toHaveTextContent("Choose a role.");
  });

  it("does not open when its label is clicked, as a text field's label would focus it", async () => {
    const user = userEvent.setup();
    render(<AccessSelect />);

    await user.click(screen.getByText("Access"));

    expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
  });

  it("does not open when disabled", async () => {
    const user = userEvent.setup();
    render(<AccessSelect disabled />);

    await user.click(trigger());

    expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
  });
});
