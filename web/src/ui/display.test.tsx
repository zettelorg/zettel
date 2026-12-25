import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Inbox } from "lucide-react";
import { describe, expect, it, vi } from "vitest";

import { Avatar, AvatarGroup, initials } from "./Avatar";
import { Badge } from "./Badge";
import { cx } from "./cx";
import { EmptyState } from "./EmptyState";
import { Icon } from "./Icon";
import { Skeleton } from "./Skeleton";
import { Spinner } from "./Spinner";
import { Tab, TabList, TabPanel, Tabs } from "./Tabs";
import { Tag } from "./Tag";
import { VisuallyHidden } from "./VisuallyHidden";

describe("cx", () => {
  it("joins what is truthy", () => {
    expect(cx("a", false, null, undefined, "", "b")).toBe("a b");
  });
});

describe("Avatar", () => {
  it.each([
    ["Mara Kessler", "MK"],
    ["mara", "M"],
    ["  Juno   van der Park ", "JP"],
    ["Élise Ødegård", "ÉØ"],
    ["", ""],
  ])("takes the initials of %o", (name, expected) => {
    expect(initials(name)).toBe(expected);
  });

  it("is an image named after the person, showing initials without a picture", () => {
    render(<Avatar name="Mara Kessler" />);
    expect(screen.getByRole("img", { name: "Mara Kessler" })).toHaveTextContent("MK");
  });

  it("is hidden from screen readers when the name is printed beside it", () => {
    render(<Avatar name="Mara Kessler" decorative />);
    expect(screen.queryByRole("img")).not.toBeInTheDocument();
  });

  it("names everyone in a group and collapses the overflow", () => {
    const people = ["Tobin Reyes", "Ines Varga", "Mara Kessler", "Juno Park"].map((name) => ({
      name,
    }));
    render(<AvatarGroup label="Viewing now" people={people} max={2} />);

    const group = screen.getByRole("img", {
      name: "Viewing now: Tobin Reyes, Ines Varga, Mara Kessler, Juno Park",
    });
    expect(group).toHaveTextContent("TRIV+2");
  });
});

describe("Tag", () => {
  it("has a named remove button when it can be removed", async () => {
    const user = userEvent.setup();
    const onRemove = vi.fn();
    render(
      <Tag color="blue" onRemove={onRemove} removeLabel="Remove tag Sync">
        Sync
      </Tag>,
    );

    await user.click(screen.getByRole("button", { name: "Remove tag Sync" }));

    expect(onRemove).toHaveBeenCalledOnce();
  });

  it("is plain text otherwise", () => {
    render(<Tag dot>In review</Tag>);
    expect(screen.getByText("In review")).toBeInTheDocument();
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
  });
});

describe("Icon", () => {
  it("is hidden from screen readers unless it is named", () => {
    const { container, rerender } = render(<Icon icon={Inbox} />);
    expect(container.querySelector("svg")).toHaveAttribute("aria-hidden", "true");

    rerender(<Icon icon={Inbox} label="Inbox" />);
    expect(screen.getByRole("img", { name: "Inbox" })).toBeInTheDocument();
  });
});

describe("Spinner", () => {
  it("is a status that says what is loading", () => {
    render(<Spinner label="Importing" />);
    expect(screen.getByRole("status", { name: "Importing" })).toBeInTheDocument();
  });

  it("is silent beside text that already says so", () => {
    render(<Spinner label={null} />);
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
  });
});

describe("the quiet pieces", () => {
  it("hides a skeleton from screen readers", () => {
    const { container } = render(<Skeleton className="w-10" />);
    expect(container.firstChild).toHaveAttribute("aria-hidden", "true");
  });

  it("keeps visually hidden text in the accessible name", () => {
    render(
      <button type="button">
        3<VisuallyHidden> unread notifications</VisuallyHidden>
      </button>,
    );
    expect(screen.getByRole("button", { name: /^3\s*unread notifications$/ })).toBeInTheDocument();
  });

  it("shows an empty state with its one action", () => {
    render(
      <EmptyState
        icon={Inbox}
        title="Nothing in your inbox"
        description="Mentions arrive here."
        action={<button type="button">Go to a page</button>}
      />,
    );
    expect(screen.getByText("Nothing in your inbox")).toBeInTheDocument();
    expect(screen.getByText("Mentions arrive here.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Go to a page" })).toBeInTheDocument();
  });

  it("renders a badge as text", () => {
    render(<Badge tone="warn">Offline</Badge>);
    expect(screen.getByText("Offline")).toBeInTheDocument();
  });
});

describe("Tabs", () => {
  function Views() {
    return (
      <Tabs defaultValue="table">
        <TabList aria-label="Views">
          <Tab value="table">Table</Tab>
          <Tab value="calendar" disabled>
            Calendar
          </Tab>
          <Tab value="board">Board</Tab>
        </TabList>
        <TabPanel value="table">Eight pages</TabPanel>
        <TabPanel value="calendar">January</TabPanel>
        <TabPanel value="board">Four columns</TabPanel>
      </Tabs>
    );
  }

  it("shows the panel of the selected tab", async () => {
    const user = userEvent.setup();
    render(<Views />);
    expect(screen.getByRole("tab", { name: "Table" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("tabpanel")).toHaveTextContent("Eight pages");

    await user.click(screen.getByRole("tab", { name: "Board" }));

    expect(screen.getByRole("tab", { name: "Board" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("tabpanel")).toHaveTextContent("Four columns");
  });

  it("moves between tabs with the arrow keys, Home and End", async () => {
    const user = userEvent.setup();
    render(<Views />);

    await user.tab();
    expect(screen.getByRole("tab", { name: "Table" })).toHaveFocus();

    await user.keyboard("{End}");
    expect(screen.getByRole("tab", { name: "Board" })).toHaveFocus();

    await user.keyboard("{Home}");
    expect(screen.getByRole("tab", { name: "Table" })).toHaveFocus();

    await user.keyboard("{ArrowLeft}{Enter}");
    expect(screen.getByRole("tab", { name: "Board" })).toHaveFocus();
    expect(screen.getByRole("tabpanel")).toHaveTextContent("Four columns");
  });

  it("does not select a disabled tab", async () => {
    const user = userEvent.setup();
    render(<Views />);

    await user.click(screen.getByRole("tab", { name: "Calendar" }));

    expect(screen.getByRole("tabpanel")).toHaveTextContent("Eight pages");
  });
});
