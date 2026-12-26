import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Star } from "lucide-react";
import { createRef } from "react";
import { describe, expect, it, vi } from "vitest";

import { Button } from "./Button";
import { IconButton } from "./IconButton";

describe("Button", () => {
  it("runs its action on click, Enter and Space, and never submits a form by accident", async () => {
    const user = userEvent.setup();
    const onClick = vi.fn();
    const onSubmit = vi.fn();
    render(
      <form onSubmit={onSubmit}>
        <Button onClick={onClick}>Save</Button>
      </form>,
    );
    const button = screen.getByRole("button", { name: "Save" });

    await user.click(button);
    await user.keyboard("{Enter}");
    await user.keyboard(" ");

    expect(onClick).toHaveBeenCalledTimes(3);
    expect(onSubmit).not.toHaveBeenCalled();
    expect(button).toHaveAttribute("type", "button");
  });

  it("does nothing and leaves the tab order when disabled", async () => {
    const user = userEvent.setup();
    const onClick = vi.fn();
    render(
      <Button disabled onClick={onClick}>
        Save
      </Button>,
    );

    await user.click(screen.getByRole("button", { name: "Save" }));
    await user.tab();

    expect(onClick).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "Save" })).toBeDisabled();
    expect(document.body).toHaveFocus();
  });

  it("stays focusable but stops clicks while loading", async () => {
    const user = userEvent.setup();
    const onClick = vi.fn();
    render(
      <Button loading onClick={onClick}>
        Saving
      </Button>,
    );
    const button = screen.getByRole("button", { name: "Saving" });

    await user.tab();
    await user.keyboard("{Enter}");
    await user.click(button);

    expect(button).toHaveFocus();
    expect(button).toHaveAttribute("aria-busy", "true");
    expect(button).toHaveAttribute("aria-disabled", "true");
    expect(onClick).not.toHaveBeenCalled();
  });

  it("gives its element to a ref", () => {
    const ref = createRef<HTMLButtonElement>();
    render(<Button ref={ref}>Save</Button>);
    expect(ref.current).toBe(screen.getByRole("button", { name: "Save" }));
  });
});

describe("IconButton", () => {
  it("is named by its label", async () => {
    const user = userEvent.setup();
    const onClick = vi.fn();
    render(<IconButton icon={Star} label="Favourite" onClick={onClick} />);

    await user.click(screen.getByRole("button", { name: "Favourite" }));

    expect(onClick).toHaveBeenCalledOnce();
  });

  it("reports its pressed state only when it is a toggle", () => {
    const { rerender } = render(<IconButton icon={Star} label="Favourite" />);
    expect(screen.getByRole("button")).not.toHaveAttribute("aria-pressed");

    rerender(<IconButton icon={Star} label="Favourite" pressed />);
    expect(screen.getByRole("button", { pressed: true })).toBeInTheDocument();

    rerender(<IconButton icon={Star} label="Favourite" pressed={false} />);
    expect(screen.getByRole("button", { pressed: false })).toBeInTheDocument();
  });

  it("does nothing when disabled", async () => {
    const user = userEvent.setup();
    const onClick = vi.fn();
    render(<IconButton icon={Star} label="Favourite" disabled onClick={onClick} />);

    await user.click(screen.getByRole("button", { name: "Favourite" }));

    expect(onClick).not.toHaveBeenCalled();
  });
});
