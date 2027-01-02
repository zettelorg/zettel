import { act, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import { later } from "./later";

function part() {
  const answers: { come: () => void; fail: () => void }[] = [];
  const load = vi.fn(
    () =>
      new Promise<{ Part: () => string }>((resolve, reject) =>
        answers.push({
          come: () => resolve({ Part: () => "the part" }),
          fail: () => reject(new TypeError("no connection")),
        }),
      ),
  );
  const usePart = later(load);
  function Shown() {
    const code = usePart();
    if (code.is === "here") return <code.parts.Part />;
    if (code.is === "coming") return "coming";
    return <button onClick={code.again}>{code.isStubborn ? "stubborn" : "lost"}</button>;
  }
  const answer = (how: "come" | "fail") =>
    act(async () => {
      answers.at(-1)?.[how]();
      await Promise.resolve();
    });
  return { load, answer, Shown };
}

it("is fetched once, and there at once the next time", async () => {
  const { load, answer, Shown } = part();
  const first = render(<Shown />);
  expect(first.container).toHaveTextContent("coming");
  await answer("come");
  expect(first.container).toHaveTextContent("the part");
  first.unmount();
  expect(render(<Shown />).container).toHaveTextContent("the part");
  expect(load).toHaveBeenCalledTimes(1);
});

it("is asked for again when somebody wants that, and when the connection is back", async () => {
  const { load, answer, Shown } = part();
  const { container } = render(<Shown />);
  await answer("fail");
  act(() => screen.getByRole("button", { name: "lost" }).click());
  expect(container).toHaveTextContent("coming");
  await answer("fail");
  expect(screen.getByRole("button", { name: "stubborn" })).toBeInTheDocument();
  act(() => void window.dispatchEvent(new Event("online")));
  await answer("come");
  expect(container).toHaveTextContent("the part");
  expect(load).toHaveBeenCalledTimes(3);
});

it("is asked for anew by whoever shows it after it was lost", async () => {
  const { answer, Shown } = part();
  const first = render(<Shown />);
  await answer("fail");
  first.unmount();
  const next = render(<Shown />);
  expect(next.container).toHaveTextContent("coming");
  await answer("come");
  expect(next.container).toHaveTextContent("the part");
});

/** Whoever uses `lazy` takes the whole screen along if its file does not come. Here that is the screen itself, or is looked after. */
const MAY_BE_LAZY = [
  // What the editor has said, which is there by then.
  "../editor/index.ts",
  // Screens of their own.
  "../features/settings/pages.ts",
  "../features/tags/lazy.ts",
  "../features/visitor/index.ts",
  "../main.tsx",
  // With a boundary around it.
  "../app/root-layout.tsx",
];

it("is what a part of a screen is, and not `lazy` of React", () => {
  const sources = import.meta.glob<string>("../**/*.{ts,tsx}", {
    eager: true,
    query: "?raw",
    import: "default",
  });
  const lazy = Object.entries(sources).filter(
    ([file, text]) => !/\.test\.tsx?$/u.test(file) && /\blazy\(/u.test(text),
  );
  expect(lazy.map(([file]) => file).toSorted()).toEqual(MAY_BE_LAZY.toSorted());
});
