import { act, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { emulateScrolling, setClientHeight } from "../test/dom";
import {
  computeRowRange,
  DEFAULT_MAX_ROWS,
  scrollTopForRow,
  useRowWindow,
  type RowAlign,
} from "./rowWindow";

const base = { count: 10_000, visibleRows: 20, overscan: 6, maxRows: 60 };

describe("computeRowRange", () => {
  it.each([
    { name: "at the top", firstVisible: 0, start: 0, end: 26 },
    { name: "in the middle", firstVisible: 5000, start: 4994, end: 5026 },
    { name: "at the end", firstVisible: 9980, start: 9974, end: 10_000 },
    { name: "scrolled past the end", firstVisible: 20_000, start: 9974, end: 10_000 },
    { name: "at a negative offset", firstVisible: -5, start: 0, end: 26 },
  ])("renders the rows in view and the overscan $name", ({ firstVisible, start, end }) => {
    expect(computeRowRange({ ...base, firstVisible })).toEqual({ start, end });
  });

  it("renders nothing for an empty list", () => {
    expect(computeRowRange({ ...base, count: 0, firstVisible: 0 })).toEqual({ start: 0, end: 0 });
  });

  it("renders a short list whole", () => {
    expect(computeRowRange({ ...base, count: 7, firstVisible: 0 })).toEqual({ start: 0, end: 7 });
  });

  it("renders one row before the viewport has been measured", () => {
    const range = computeRowRange({ ...base, visibleRows: 0, firstVisible: 0 });
    expect(range).toEqual({ start: 0, end: 7 });
  });

  it("shrinks the overscan to stay under the cap", () => {
    const range = computeRowRange({ ...base, visibleRows: 56, firstVisible: 500 });
    expect(range).toEqual({ start: 498, end: 558 });
    expect(range.end - range.start).toBe(60);
  });

  it("never drops a row that is in view, even over the cap", () => {
    const range = computeRowRange({ ...base, visibleRows: 80, firstVisible: 500 });
    expect(range).toEqual({ start: 500, end: 580 });
  });

  it("stays within the cap at every scroll position", () => {
    for (let firstVisible = 0; firstVisible < 10_000; firstVisible += 37) {
      const { start, end } = computeRowRange({ ...base, visibleRows: 45, firstVisible });
      expect(end - start).toBeLessThanOrEqual(60);
      expect(start).toBeLessThanOrEqual(firstVisible);
      expect(end).toBeGreaterThanOrEqual(Math.min(firstVisible + 45, 10_000));
    }
  });
});

describe("scrollTopForRow", () => {
  const view = { rowHeight: 30, viewportHeight: 300 };

  it.each<{ name: string; index: number; scrollTop: number; align: RowAlign; expected: number }>([
    {
      name: "leaves a visible row alone",
      index: 12,
      scrollTop: 300,
      align: "nearest",
      expected: 300,
    },
    { name: "scrolls up to a row above", index: 3, scrollTop: 300, align: "nearest", expected: 90 },
    {
      name: "scrolls down to a row below",
      index: 30,
      scrollTop: 300,
      align: "nearest",
      expected: 630,
    },
    {
      name: "reveals a row cut off at the bottom",
      index: 19,
      scrollTop: 295,
      align: "nearest",
      expected: 300,
    },
    { name: "puts a row at the top", index: 50, scrollTop: 0, align: "start", expected: 1500 },
    { name: "centres a row", index: 50, scrollTop: 0, align: "center", expected: 1365 },
    {
      name: "does not centre past the top",
      index: 1,
      scrollTop: 600,
      align: "center",
      expected: 0,
    },
  ])("$name", ({ index, scrollTop, align, expected }) => {
    expect(scrollTopForRow({ ...view, index, scrollTop, align })).toBe(expected);
  });
});

interface ListProps {
  rowHeight?: number;
  count?: number;
  pinnedIndex?: number | null;
  jumpTo?: number;
}

function List({ rowHeight = 30, count = 10_000, pinnedIndex = null, jumpTo = 0 }: ListProps) {
  const { scrollRef, totalHeight, rows, scrollToIndex } = useRowWindow({
    count,
    rowHeight,
    pinnedIndex,
  });
  return (
    <>
      <div ref={scrollRef} data-testid="scroller">
        <ul style={{ height: totalHeight }}>
          {rows.map(({ index, top }) => (
            <li key={index} style={{ top }}>
              Row {index}
            </li>
          ))}
        </ul>
      </div>
      <button type="button" onClick={() => scrollToIndex(jumpTo)}>
        Jump
      </button>
    </>
  );
}

function scrollList(top: number) {
  const scroller = screen.getByTestId("scroller");
  scroller.scrollTop = top;
  fireEvent.scroll(scroller);
}

function measure(height: number) {
  act(() => {
    setClientHeight(screen.getByTestId("scroller"), height);
  });
}

function rowIndexes(): number[] {
  return screen.getAllByRole("listitem").map((row) => Number(row.textContent.replace("Row ", "")));
}

describe("useRowWindow", () => {
  it("keeps at most 60 of 10,000 rows in the DOM wherever the list is scrolled", () => {
    render(<List />);
    measure(900);

    for (const top of [0, 45, 1234, 150_000, 299_100, 9_999_999]) {
      scrollList(top);
      const rows = rowIndexes();
      expect(rows.length).toBeLessThanOrEqual(DEFAULT_MAX_ROWS);
      expect(rows.length).toBeGreaterThanOrEqual(31);
    }
    expect(screen.getByRole("list")).toHaveStyle({ height: "300000px" });
  });

  it("renders the rows around the scroll position, each at its offset", () => {
    render(<List />);
    measure(300);
    scrollList(3000);

    const rows = rowIndexes();
    expect(rows[0]).toBe(94);
    expect(rows.at(-1)).toBe(116);
    expect(screen.getByText("Row 100")).toHaveStyle({ top: "3000px" });
    expect(screen.queryByText("Row 0")).not.toBeInTheDocument();
  });

  it("follows the viewport when it grows", () => {
    render(<List />);
    measure(300);
    expect(rowIndexes()).toHaveLength(17);

    measure(600);
    expect(rowIndexes()).toHaveLength(27);
  });

  it("keeps the pinned row in the DOM after it scrolls away, within the cap", () => {
    render(<List pinnedIndex={2} />);
    measure(1500);
    scrollList(60_000);

    const rows = rowIndexes();
    expect(rows[0]).toBe(2);
    expect(rows[1]).toBeGreaterThan(1990);
    expect(rows.length).toBeLessThanOrEqual(DEFAULT_MAX_ROWS);
  });

  it("ignores a pinned row that the list no longer has", () => {
    render(<List count={5} pinnedIndex={40} />);
    measure(300);

    expect(rowIndexes()).toEqual([0, 1, 2, 3, 4]);
  });

  it("keeps the same row at the top when the rows change height", () => {
    const { rerender } = render(<List />);
    measure(300);
    scrollList(3000);
    expect(screen.getByText("Row 100")).toHaveStyle({ top: "3000px" });

    rerender(<List rowHeight={40} />);

    expect(screen.getByTestId("scroller").scrollTop).toBe(4000);
    expect(screen.getByText("Row 100")).toHaveStyle({ top: "4000px" });
    expect(rowIndexes()[0]).toBe(94);
  });

  it("lands on the same row near the end, where a shorter list pulls the position back", () => {
    // What Chrome does: 100 rows of 40px in a 300px viewport, scrolled to 3000, is row 75. At
    // 30px the list is 3000px tall and the browser moves the position to 2700 before any code
    // runs. Row 75 is at 2250.
    const { rerender } = render(<List count={100} rowHeight={40} />);
    const scroller = screen.getByTestId("scroller");
    emulateScrolling(scroller);
    measure(300);
    scrollList(3000);
    expect(scroller.scrollTop).toBe(3000);

    rerender(<List count={100} rowHeight={30} />);

    expect(scroller.scrollTop).toBe(2250);
    expect(screen.getByText("Row 75")).toHaveStyle({ top: "2250px" });

    rerender(<List count={100} rowHeight={40} />);
    expect(scroller.scrollTop).toBe(3000);
  });

  it("shows the last rows when the list shrinks under the scroll position", () => {
    const { rerender } = render(<List pinnedIndex={5000} />);
    measure(300);
    scrollList(150_000);
    expect(screen.getByText("Row 5000")).toBeInTheDocument();

    rerender(<List count={40} pinnedIndex={5000} />);

    const rows = rowIndexes();
    expect(rows.at(-1)).toBe(39);
    expect(rows).not.toContain(5000);
  });

  it("scrolls a row into view, which renders it", () => {
    render(<List jumpTo={5000} />);
    measure(300);
    expect(screen.queryByText("Row 5000")).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Jump" }));

    expect(screen.getByTestId("scroller").scrollTop).toBe(5000 * 30 + 30 - 300);
    expect(screen.getByText("Row 5000")).toBeInTheDocument();
  });

  it("clamps a jump beyond the end to the last row", () => {
    render(<List count={100} jumpTo={500} />);
    measure(300);

    fireEvent.click(screen.getByRole("button", { name: "Jump" }));

    expect(screen.getByText("Row 99")).toBeInTheDocument();
  });
});
