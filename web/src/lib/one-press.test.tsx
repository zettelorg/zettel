import { act, fireEvent, render, renderHook, screen } from "@testing-library/react";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";

import { HELD_KEY_MS, SECOND_PRESS_MS, useNewPress, useOnePress } from "./one-press";

function Sender({ send }: { send: () => void }) {
  const [pending, setPending] = useState(false);
  const press = useOnePress(pending);
  return (
    <>
      <button type="button" onClick={() => press(send)}>
        Send
      </button>
      <button type="button" onClick={() => setPending((was) => !was)}>
        {pending ? "Answer" : "Begin"}
      </button>
    </>
  );
}

const click = (name: string) => act(() => screen.getByRole("button", { name }).click());

describe("a button that sends once", () => {
  it("takes the second press of a double press for the same one, before anything is drawn anew", () => {
    const send = vi.fn<() => void>();
    render(<Sender send={send} />);
    // Both in one turn, as a double click on a slow device: nothing is drawn in between.
    act(() => {
      screen.getByRole("button", { name: "Send" }).click();
      screen.getByRole("button", { name: "Send" }).click();
    });
    expect(send).toHaveBeenCalledTimes(1);
  });

  it("sends nothing while the request is on its way, however late the press", () => {
    const send = vi.fn<() => void>();
    const now = Date.now();
    render(<Sender send={send} />);
    click("Send");
    click("Begin");
    vi.spyOn(Date, "now").mockReturnValue(now + 10 * SECOND_PRESS_MS);
    click("Send");
    expect(send).toHaveBeenCalledTimes(1);
  });

  it("sends again once the request has ended", () => {
    const send = vi.fn<() => void>();
    render(<Sender send={send} />);
    click("Send");
    click("Begin");
    click("Answer");
    click("Send");
    expect(send).toHaveBeenCalledTimes(2);
  });

  it("sends again after an answer that came before anything was drawn as waiting", () => {
    const send = vi.fn<() => void>();
    const { result, rerender } = renderHook(({ ended }) => useOnePress(false, ended), {
      initialProps: { ended: 0 },
    });
    result.current(send);
    rerender({ ended: 0 });
    result.current(send);
    expect(send).toHaveBeenCalledTimes(1);
    rerender({ ended: 1 });
    result.current(send);
    expect(send).toHaveBeenCalledTimes(2);
  });

  it("is not stuck by a press that started no request: a moment later it sends", () => {
    const send = vi.fn<() => void>();
    const now = Date.now();
    render(<Sender send={send} />);
    vi.spyOn(Date, "now").mockReturnValue(now);
    click("Send");
    vi.spyOn(Date, "now").mockReturnValue(now + SECOND_PRESS_MS - 1);
    click("Send");
    expect(send).toHaveBeenCalledTimes(1);
    vi.spyOn(Date, "now").mockReturnValue(now + SECOND_PRESS_MS);
    click("Send");
    expect(send).toHaveBeenCalledTimes(2);
  });
});

/** A row of things, each taken by a press, as the tags of a page are. */
function Row({ take }: { take: () => void }) {
  const press = useNewPress();
  return (
    <div onKeyDownCapture={press.key}>
      <button type="button" onClick={() => press.act(take)}>
        Take
      </button>
    </div>
  );
}

describe("a press that takes the next thing in a row", () => {
  /** Time that the test moves by hand. */
  function clock() {
    let now = 1_000_000;
    vi.spyOn(Date, "now").mockImplementation(() => now);
    return (ms: number) => {
      now += ms;
    };
  }

  it("takes one for presses that follow each other faster than a held key repeats", () => {
    const take = vi.fn<() => void>();
    const pass = clock();
    render(<Row take={take} />);
    click("Take");
    pass(HELD_KEY_MS - 1);
    click("Take");
    expect(take).toHaveBeenCalledTimes(1);
  });

  it("takes the next one for a press of its own", () => {
    const take = vi.fn<() => void>();
    const pass = clock();
    render(<Row take={take} />);
    click("Take");
    pass(HELD_KEY_MS);
    click("Take");
    expect(take).toHaveBeenCalledTimes(2);
  });

  it("takes nothing more however long a key stays down: every press puts the moment off", () => {
    const take = vi.fn<() => void>();
    const pass = clock();
    render(<Row take={take} />);
    click("Take");
    for (let n = 0; n < 40; n += 1) {
      pass(50);
      click("Take");
    }
    expect(take).toHaveBeenCalledTimes(1);
    pass(HELD_KEY_MS);
    click("Take");
    expect(take).toHaveBeenCalledTimes(2);
  });

  it("takes nothing for a key that says that it repeats, whenever it does", () => {
    const take = vi.fn<() => void>();
    const pass = clock();
    render(<Row take={take} />);
    const button = screen.getByRole("button", { name: "Take" });
    click("Take");
    // The pause before a held key begins to repeat is longer than any press takes.
    pass(2 * HELD_KEY_MS);
    act(() => {
      fireEvent.keyDown(button, { key: "Enter", repeat: true });
      button.click();
    });
    expect(take).toHaveBeenCalledTimes(1);
  });
});
