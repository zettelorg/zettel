import { act, renderHook } from "@testing-library/react";
import { describe, expect, expectTypeOf, it } from "vitest";

import { deferred } from "@/test/deferred";

import { hasDraft, keepDraft } from "./drafts";
import { useFormDraft } from "./form-draft";
import { SecretText } from "./secret-text";

const colours = ["red", "blue"] as const;

const form = (name = "") =>
  renderHook(() =>
    useFormDraft("thing:1", (kept) => ({
      name: kept.text("name", name),
      colour: kept.choice("colour", colours, "red"),
    })),
  );

describe("the fields of a form", () => {
  it("are there again when the form is opened again, as they were typed and chosen", () => {
    const first = form();
    // Both before the form is drawn again.
    act(() => {
      first.result.current.change({ name: "Desi" });
      first.result.current.change({ colour: "blue" });
    });
    expect(first.result.current.fields).toEqual({ name: "Desi", colour: "blue" });
    first.unmount();
    expect(form().result.current.fields).toEqual({ name: "Desi", colour: "blue" });
  });

  it("begin anew once they are stored or given up", () => {
    const { result, unmount } = form();
    act(() => result.current.change({ name: "Design" }));
    result.current.forget();
    unmount();
    expect(form().result.current.fields).toEqual({ name: "", colour: "red" });
  });

  it("are not kept while they are as the form begins", () => {
    const { result } = form("Design");
    act(() => result.current.change({ name: "Desig" }));
    expect(hasDraft("form-draft:thing:1")).toBe(true);
    act(() => result.current.change({ name: "Design" }));
    expect(hasDraft("form-draft:thing:1")).toBe(false);
  });

  it("hold nothing that the form does not know", () => {
    keepDraft("form-draft:thing:1", {
      fields: { name: 7, colour: { value: "green", over: "red" } },
    });
    expect(form("Design").result.current.fields).toEqual({ name: "Design", colour: "red" });
  });

  it("are forgotten once the server has them, also when the form has gone by then", async () => {
    const { result, unmount } = form();
    act(() => result.current.change({ name: "Design" }));
    const answered = deferred();
    result.current.storedBy(answered.promise);
    unmount();
    expect(hasDraft("form-draft:thing:1")).toBe(true);
    await act(() => {
      answered.resolve();
      return answered.promise;
    });
    expect(hasDraft("form-draft:thing:1")).toBe(false);
  });

  it("stay kept when they were not stored, and when something was typed after they were sent", async () => {
    const { result } = form();
    act(() => result.current.change({ name: "Design" }));
    const refused = Promise.reject(new Error("no"));
    result.current.storedBy(refused);
    await refused.catch(() => undefined);
    expect(hasDraft("form-draft:thing:1")).toBe(true);

    const answered = deferred();
    result.current.storedBy(answered.promise);
    act(() => result.current.change({ name: "Design and print" }));
    await act(() => {
      answered.resolve();
      return answered.promise;
    });
    expect(form().result.current.fields.name).toBe("Design and print");
  });

  /** A form for a link that shows `shows` and is called `name` by now. */
  const linkForm = (name: string, shows: "all" | "one") =>
    renderHook(() =>
      useFormDraft("link:1", (kept) => ({
        name: kept.text("name", name),
        shows: kept.choice("shows", ["all", "one"], shows),
      })),
    ).result;

  it("are as the server has them now, but for those that were typed", () => {
    const first = linkForm("For Ben", "all");
    act(() => first.current.change({ name: "For Ben and Cy" }));
    // Somebody has narrowed the link since. Nobody undoes that by saving a name.
    const later = linkForm("For Ben", "one");
    expect(later.current.fields).toEqual({ name: "For Ben and Cy", shows: "one" });
    expect(later.current.since).toBe("as_it_was");
  });

  it("say so when one that was typed has changed since, until somebody types on", () => {
    const first = linkForm("For Ben", "all");
    act(() => first.current.change({ shows: "one", name: "For Cy" }));
    const later = linkForm("For the club", "all");
    expect(later.current).toMatchObject({
      fields: { name: "For Cy", shows: "one" },
      since: "changed",
    });
    act(() => later.current.change({ name: "For Cy and Ben" }));
    expect(later.current.since).toBe("as_it_was");
  });

  it("say nothing of a field that somebody else has given the same value", () => {
    const first = linkForm("For Ben", "all");
    act(() => first.current.change({ shows: "one" }));
    expect(linkForm("For Ben", "one").current).toMatchObject({
      fields: { name: "For Ben", shows: "one" },
      since: "as_it_was",
    });
  });

  it("stand over what was stored last, once a form that stays has saved something", async () => {
    const nameForm = (name: string) =>
      renderHook(() => useFormDraft("name:1", (kept) => ({ name: kept.text("name", name) })))
        .result;
    const stays = nameForm("Ana");
    const save = async (typed: string, meanwhile?: string) => {
      const answered = deferred();
      act(() => stays.current.change({ name: typed }));
      stays.current.storedBy(answered.promise);
      if (meanwhile !== undefined) act(() => stays.current.change({ name: meanwhile }));
      await act(() => {
        answered.resolve();
        return answered.promise;
      });
    };
    await save("Anna ");
    expect(hasDraft("form-draft:name:1")).toBe(false);
    // Her own change is no change by somebody else.
    act(() => stays.current.change({ name: "Anne" }));
    expect(nameForm("Anna").current).toMatchObject({
      fields: { name: "Anne" },
      since: "as_it_was",
    });
    // The name from before is another one now, and kept like any other.
    act(() => stays.current.change({ name: "Ana" }));
    expect(nameForm("Anna").current.fields.name).toBe("Ana");

    await save("Hanna", "Hannah");
    expect(nameForm("Hanna").current).toMatchObject({
      fields: { name: "Hannah" },
      since: "as_it_was",
    });
  });

  it("take text and nothing else: a secret is none", () => {
    const secret = new SecretText("sk-made-up");
    // What a form may begin with. One with a secret in it cannot be kept.
    type Begin = Parameters<typeof useFormDraft>[1];
    expectTypeOf(() => ({ name: "", key: "" })).toExtend<Begin>();
    expectTypeOf(() => ({ name: "", key: secret })).not.toExtend<Begin>();
    expect(JSON.stringify({ secret, text: String(secret) })).not.toContain("made-up");
    expect(secret.expose()).toBe("sk-made-up");
  });
});
