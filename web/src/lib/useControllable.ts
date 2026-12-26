import { useCallback, useState } from "react";

/**
 * State that the owner may hold or leave to the component. With `controlled` given it is the
 * value; without, the component keeps its own, starting at `initial`. Either way every change is
 * reported through `onChange`.
 */
export function useControllable<Value>(
  controlled: Value | undefined,
  initial: Value,
  onChange?: (value: Value) => void,
): [Value, (next: Value) => void] {
  const [own, setOwn] = useState(initial);
  const set = useCallback(
    (next: Value) => {
      setOwn(next);
      onChange?.(next);
    },
    [onChange],
  );
  return [controlled ?? own, set];
}
