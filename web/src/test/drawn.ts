import { act } from "@testing-library/react";

/**
 * Waits until the browser has drawn twice: a field takes the keyboard in the frame after it has appeared. For a test
 * that something has *not* got it.
 */
export async function drawn(): Promise<void> {
  for (let frame = 0; frame < 2; frame++) {
    await act(() => new Promise<void>((resolve) => requestAnimationFrame(() => resolve())));
  }
}
