import { act, renderHook } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { hasDraft } from "@/lib/drafts";
import { runErasers } from "@/lib/erasers";

import { useNamesToAdd } from "./names-to-add";

const KEPT = "form-draft:names:1";
const open = () => renderHook(() => useNamesToAdd("names:1"));

/** What a reload does to a tab: its memory is gone, and what the browser keeps is there. */
const reload = () => runErasers();

/** Types a name and sends it. */
function enter({ result }: ReturnType<typeof open>, name: string): void {
  act(() => result.current.type(name));
  act(() => result.current.sent(name));
}

describe("names that are typed one after the other", () => {
  it("leave the field free at once, and are kept until the server has them", () => {
    const field = open();
    enter(field, "Vacation");
    expect(field.result.current.typed).toBe("");
    expect(hasDraft(KEPT)).toBe(true);
    act(() => field.result.current.ended("Vacation", "added"));
    expect(field.result.current.typed).toBe("");
    expect(hasDraft(KEPT)).toBe(false);
  });

  it("are there again after a reload while the server was silent, one after the other", async () => {
    const before = open();
    enter(before, "Vacation");
    enter(before, "Holidays");
    act(() => before.result.current.type("Time o"));
    before.unmount();
    await reload();
    const after = open();
    // What was in the field first, and then those that nobody has heard of.
    expect(after.result.current.typed).toBe("Time o");
    act(() => after.result.current.sent("Time off"));
    expect(after.result.current.typed).toBe("Vacation");
    act(() => after.result.current.sent("Vacation"));
    expect(after.result.current.typed).toBe("Holidays");
  });

  it("come back when they were not added, but never over what is typed by then", () => {
    const field = open();
    enter(field, "Vacation");
    act(() => field.result.current.ended("Vacation", "not_added"));
    expect(field.result.current.typed).toBe("Vacation");

    act(() => field.result.current.sent("Vacation"));
    act(() => field.result.current.type("Holi"));
    act(() => field.result.current.ended("Vacation", "not_added"));
    expect(field.result.current.typed).toBe("Holi");
    // It waits for the field to be free.
    act(() => field.result.current.sent("Holidays"));
    expect(field.result.current.typed).toBe("Vacation");
    act(() => field.result.current.ended("Holidays", "added"));
    expect(hasDraft(KEPT)).toBe(true);
  });

  it("stay kept when the screen has gone before the refusal", () => {
    const field = open();
    enter(field, "Vacation");
    field.unmount();
    field.result.current.ended("Vacation", "not_added");
    expect(open().result.current.typed).toBe("Vacation");
  });

  it("are not shown again by a field that is opened anew while they are on their way", () => {
    const first = open();
    enter(first, "Vacation");
    first.unmount();
    const again = open();
    expect(again.result.current.typed).toBe("");
    act(() => first.result.current.ended("Vacation", "added"));
    expect(hasDraft(KEPT)).toBe(false);
  });

  it.each(["added", "not_added"] as const)(
    "leave what is typed in a field that was opened anew when one of the last field was %s",
    async (how) => {
      const first = open();
      enter(first, "Vacation");
      first.unmount();
      const again = open();
      act(() => again.result.current.type("Holidays"));
      act(() => first.result.current.ended("Vacation", how));
      expect(again.result.current.typed).toBe("Holidays");
      again.unmount();
      await reload();
      // Also after a reload before the next letter, and with it the one that was not added.
      const later = open();
      expect(later.result.current.typed).toBe("Holidays");
      act(() => later.result.current.sent("Holidays"));
      expect(later.result.current.typed).toBe(how === "added" ? "" : "Vacation");
    },
  );
});
