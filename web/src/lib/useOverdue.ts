import { useEffect, useState } from "react";

/**
 * True once `busy` has lasted longer than `patience` milliseconds, and false again when it ends:
 * the moment a dialog that holds its user for a request lets go of them.
 */
export function useOverdue(busy: boolean, patience: number): boolean {
  const [overdue, setOverdue] = useState(false);
  useEffect(() => {
    if (!busy) return;
    const timer = window.setTimeout(() => setOverdue(true), patience);
    return () => {
      window.clearTimeout(timer);
      setOverdue(false);
    };
  }, [busy, patience]);
  return busy && overdue;
}
