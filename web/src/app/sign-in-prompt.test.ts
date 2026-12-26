import { renderHook } from "@testing-library/react";
import { act } from "react";
import { expect, it, vi } from "vitest";

import { holdSignIn } from "@/lib/session-end";
import { deferred } from "@/test/deferred";

import { signInPrompt, useSignInPrompt } from "./sign-in-prompt";

it("is closed until something asks for a sign-in, and says which proof is wanted", () => {
  const { result } = renderHook(() => useSignInPrompt());
  expect(result.current).toBeNull();
  expect(signInPrompt.isOpen()).toBe(false);

  act(() => signInPrompt.open());
  expect(result.current).toBe("any");
  expect(signInPrompt.isOpen()).toBe(true);

  act(() => signInPrompt.close());
  expect(result.current).toBeNull();
});

it("keeps asking for fresh proof once something did, until it is closed", () => {
  const { result } = renderHook(() => useSignInPrompt());
  act(() => signInPrompt.open("fresh"));
  // A session that ended as well is settled by the same sign-in.
  act(() => signInPrompt.open());
  expect(result.current).toBe("fresh");

  act(() => signInPrompt.close());
  act(() => signInPrompt.open());
  expect(result.current).toBe("any");
});

it("waits until unsent text has been seen, and counts as open meanwhile", async () => {
  const seen = deferred();
  const stop = holdSignIn(() => seen.promise);
  const { result } = renderHook(() => useSignInPrompt());
  act(() => signInPrompt.open());
  expect(result.current).toBeNull();
  // Somebody who signs in elsewhere meanwhile finds a page that waits for that.
  expect(signInPrompt.isOpen()).toBe(true);
  await act(async () => {
    seen.resolve();
    await seen.promise;
  });
  expect(result.current).toBe("any");
  stop();
});

it("does not open after all when it was closed while it waited", async () => {
  const seen = deferred();
  const stop = holdSignIn(() => seen.promise);
  const { result } = renderHook(() => useSignInPrompt());
  act(() => signInPrompt.open());
  act(() => signInPrompt.close());
  expect(signInPrompt.isOpen()).toBe(false);
  await act(async () => {
    seen.resolve();
    await seen.promise;
  });
  expect(result.current).toBeNull();
  stop();
});

it("asks what is to be shown first only once, however often it is opened", () => {
  const seen = deferred();
  const hold = vi.fn(() => seen.promise);
  const stop = holdSignIn(hold);
  signInPrompt.open();
  signInPrompt.open();
  expect(hold).toHaveBeenCalledTimes(1);
  signInPrompt.close();
  stop();
});

it("asks for fresh proof at once: the person is signed in, and nothing of theirs is at stake", () => {
  const hold = vi.fn(() => new Promise<void>(() => undefined));
  const stop = holdSignIn(hold);
  const { result } = renderHook(() => useSignInPrompt());
  act(() => signInPrompt.open("fresh"));
  expect(result.current).toBe("fresh");
  expect(hold).not.toHaveBeenCalled();
  act(() => signInPrompt.close());
  stop();
});
