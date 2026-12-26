import { renderHook } from "@testing-library/react";
import { act } from "react";
import { expect, it } from "vitest";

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
