import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { createRef } from "react";
import { describe, expect, it, vi } from "vitest";

import { Checkbox } from "./Checkbox";
import { FormError } from "./FormError";
import { Switch } from "./Switch";
import { TextArea } from "./TextArea";
import { TextField } from "./TextField";

describe("TextField", () => {
  it("is named by its label and takes typing", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<TextField label="Workspace name" onChange={onChange} />);

    await user.type(screen.getByRole("textbox", { name: "Workspace name" }), "Fern");

    expect(screen.getByRole("textbox", { name: "Workspace name" })).toHaveValue("Fern");
    expect(onChange).toHaveBeenCalledTimes(4);
  });

  it("keeps a hidden label for screen readers", () => {
    render(<TextField label="Search people" hideLabel placeholder="Add people" />);
    expect(screen.getByRole("textbox", { name: "Search people" })).toBeInTheDocument();
  });

  it("reads its description after its name", () => {
    render(<TextField label="Slug" description="Lower-case letters and hyphens." />);
    expect(screen.getByRole("textbox", { name: "Slug" })).toHaveAccessibleDescription(
      "Lower-case letters and hyphens.",
    );
  });

  it("is marked invalid and described by its error", () => {
    const { rerender } = render(<TextField label="Password" error="Use at least 12 characters." />);
    const input = screen.getByRole("textbox", { name: "Password" });
    expect(input).toBeInvalid();
    expect(input).toHaveAccessibleDescription("Use at least 12 characters.");

    rerender(<TextField label="Password" error={null} />);
    expect(input).toBeValid();
    expect(screen.queryByText("Use at least 12 characters.")).not.toBeInTheDocument();
  });

  it("cannot be typed in when disabled", async () => {
    const user = userEvent.setup();
    render(<TextField label="Owner" defaultValue="Mara" disabled />);

    await user.type(screen.getByRole("textbox", { name: "Owner" }), "x");

    expect(screen.getByRole("textbox", { name: "Owner" })).toBeDisabled();
    expect(screen.getByRole("textbox", { name: "Owner" })).toHaveValue("Mara");
  });

  it("gives its input to a ref", () => {
    const ref = createRef<HTMLInputElement>();
    render(<TextField label="Name" ref={ref} />);
    expect(ref.current).toBe(screen.getByRole("textbox", { name: "Name" }));
  });
});

describe("TextArea", () => {
  it("is a named multi-line field with the same error wiring", async () => {
    const user = userEvent.setup();
    const ref = createRef<HTMLTextAreaElement>();
    render(<TextArea label="Reply" ref={ref} error="Could not be sent." />);
    const area = screen.getByRole("textbox", { name: "Reply" });

    await user.type(area, "One{Enter}Two");

    expect(area).toHaveValue("One\nTwo");
    expect(area).toBeInvalid();
    expect(area).toHaveAccessibleDescription("Could not be sent.");
    expect(ref.current).toBe(area);
  });
});

describe("Checkbox", () => {
  it("toggles on a click on its label and on Space", async () => {
    const user = userEvent.setup();
    const onCheckedChange = vi.fn<(checked: boolean) => void>();
    render(<Checkbox onCheckedChange={onCheckedChange}>Include subpages</Checkbox>);
    const box = screen.getByRole("checkbox", { name: "Include subpages" });

    await user.click(screen.getByText("Include subpages"));
    expect(box).toBeChecked();

    await user.keyboard(" ");
    expect(box).not.toBeChecked();
    expect(onCheckedChange.mock.calls.map(([checked]) => checked)).toEqual([true, false]);
  });

  it("reports a mixed state", () => {
    render(<Checkbox indeterminate>Some subpages</Checkbox>);
    expect(screen.getByRole("checkbox", { name: "Some subpages" })).toBePartiallyChecked();
  });

  it("does not toggle when disabled", async () => {
    const user = userEvent.setup();
    const onCheckedChange = vi.fn();
    render(
      <Checkbox disabled onCheckedChange={onCheckedChange}>
        Locked
      </Checkbox>,
    );

    await user.click(screen.getByText("Locked"));

    expect(screen.getByRole("checkbox", { name: "Locked" })).not.toBeChecked();
    expect(onCheckedChange).not.toHaveBeenCalled();
  });
});

describe("Switch", () => {
  it("is a named switch that toggles on click, Space and Enter", async () => {
    const user = userEvent.setup();
    const onCheckedChange = vi.fn();
    render(
      <Switch
        label="Public link"
        description="Read-only, without subpages."
        onCheckedChange={onCheckedChange}
      />,
    );
    const control = screen.getByRole("switch", { name: /Public link/ });
    expect(control).toHaveAccessibleDescription("Read-only, without subpages.");

    await user.click(control);
    expect(control).toBeChecked();

    await user.keyboard(" ");
    expect(control).not.toBeChecked();

    await user.keyboard("{Enter}");
    expect(control).toBeChecked();
    expect(onCheckedChange).toHaveBeenCalledTimes(3);
  });

  it("does not toggle when disabled", async () => {
    const user = userEvent.setup();
    render(<Switch label="Include subpages" disabled />);

    await user.click(screen.getByText("Include subpages"));

    expect(screen.getByRole("switch")).not.toBeChecked();
  });
});

describe("FormError", () => {
  it("announces its message", () => {
    render(<FormError>That email and password do not match.</FormError>);
    expect(screen.getByRole("alert")).toHaveTextContent("That email and password do not match.");
  });

  it.each([undefined, null, "", false])("renders nothing for %o", (message) => {
    const { container } = render(<FormError>{message}</FormError>);
    expect(container).toBeEmptyDOMElement();
  });
});
