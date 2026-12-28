import { useEffect, useState } from "react";

/**
 * A value as it is once nobody has changed it for so long, in milliseconds. While people type, what
 * is drawn from it stands still.
 */
export function useSettled<T>(value: T, quiet: number): T {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    if (Object.is(value, settled)) return;
    const timer = setTimeout(() => setSettled(value), quiet);
    return () => clearTimeout(timer);
  }, [value, settled, quiet]);
  return settled;
}
