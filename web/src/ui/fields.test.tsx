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

  it("announces an error that appears while the field is in use, in one place", async () => {
    const user = userEvent.setup();
    const { container, rerender } = render(<TextField label="Slug" />);
    const region = container.querySelector("[aria-live]");
    // The region is there before the message, or the message would not be announced.
    expect(region).toHaveAttribute("aria-live", "polite");
    expect(region).toBeEmptyDOMElement();
    await user.type(screen.getByRole("textbox", { name: "Slug" }), "Fern hill");

    rerender(<TextField label="Slug" error="No spaces." />);

    expect(region).toHaveTextContent("No spaces.");
    expect(screen.getAllByText("No spaces.")).toHaveLength(1);
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Slug" })).toHaveFocus();
    expect(screen.getByRole("textbox", { name: "Slug" })).toHaveAccessibleDescription("No spaces.");
  });

  it("gives the text to onValueChange", async () => {
    const user = userEvent.setup();
    const onValueChange = vi.fn<(value: string) => void>();
    render(<TextField label="Name" onValueChange={onValueChange} />);

    await user.type(screen.getByRole("textbox", { name: "Name" }), "Fe");

    expect(onValueChange.mock.calls.map(([value]) => value)).toEqual(["F", "Fe"]);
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

describe("TextArea, like TextField", () => {
  it("gives the text to onValueChange and still calls onChange", async () => {
    const user = userEvent.setup();
    const onValueChange = vi.fn<(value: string) => void>();
    const onChange = vi.fn();
    render(<TextArea label="Reply" onValueChange={onValueChange} onChange={onChange} />);

    await user.type(screen.getByRole("textbox", { name: "Reply" }), "ok");

    expect(onValueChange.mock.calls.map(([value]) => value)).toEqual(["o", "ok"]);
    expect(onChange).toHaveBeenCalledTimes(2);
  });

  it("keeps a caller's description beside its own description and error", () => {
    render(
      <>
        <p id="limit">500 characters at most.</p>
        <TextArea
          label="Reply"
          aria-describedby="limit"
          description="Markdown works."
          error="Too long."
        />
        <TextField label="Slug" aria-describedby="limit" description="Lower case." />
      </>,
    );
    expect(screen.getByRole("textbox", { name: "Reply" })).toHaveAccessibleDescription(
      "500 characters at most. Markdown works. Too long.",
    );
    expect(screen.getByRole("textbox", { name: "Slug" })).toHaveAccessibleDescription(
      "500 characters at most. Lower case.",
    );
  });

  it("takes the textarea's own attributes", () => {
    render(<TextArea label="Reply" rows={6} placeholder="Say something" name="reply" required />);
    const area = screen.getByRole("textbox", { name: "Reply" });
    expect(area).toHaveAttribute("rows", "6");
    expect(area).toHaveAttribute("placeholder", "Say something");
    expect(area).toHaveAttribute("name", "reply");
    expect(area).toBeRequired();
  });

  it("announces an error that appears later", () => {
    const { container, rerender } = render(<TextArea label="Reply" />);
    rerender(<TextArea label="Reply" error="Could not be sent." />);
    expect(container.querySelector("[aria-live='polite']")).toHaveTextContent("Could not be sent.");
  });
});

describe("Checkbox", () => {
  it("toggles on a click on its label and on Space", async () => {
    const user = userEvent.setup();
    const onCheckedChange = vi.fn<(checked: boolean) => void>();
    render(<Checkbox label="Include subpages" onCheckedChange={onCheckedChange} />);
    const box = screen.getByRole("checkbox", { name: "Include subpages" });

    await user.click(screen.getByText("Include subpages"));
    expect(box).toBeChecked();

    await user.keyboard(" ");
    expect(box).not.toBeChecked();
    expect(onCheckedChange.mock.calls.map(([checked]) => checked)).toEqual([true, false]);
  });

  it("reports a mixed state", () => {
    render(<Checkbox label="Some subpages" indeterminate />);
    expect(screen.getByRole("checkbox", { name: "Some subpages" })).toBePartiallyChecked();
  });

  it("is named by its label alone, with the description read once, after it", () => {
    render(<Checkbox label="Include subpages" description="Everything under this page." />);
    const box = screen.getByRole("checkbox", { name: "Include subpages" });
    expect(box).toHaveAccessibleDescription("Everything under this page.");
  });

  it("keeps a hidden label for screen readers", () => {
    render(<Checkbox label="Select row 3" hideLabel />);
    expect(screen.getByRole("checkbox", { name: "Select row 3" })).toBeInTheDocument();
  });

  it("does not toggle when disabled", async () => {
    const user = userEvent.setup();
    const onCheckedChange = vi.fn();
    render(<Checkbox label="Locked" disabled onCheckedChange={onCheckedChange} />);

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
    // The name is the label alone: a description inside it would be read twice.
    const control = screen.getByRole("switch", { name: "Public link" });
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
