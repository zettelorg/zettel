import { useSyncExternalStore } from "react";

import { today } from "@/api/days";
import type { Day } from "@/api/types";

/** A clock that is moved, or a computer that has slept, is noticed this soon at the latest. */
const OFTEN_MS = 60 * 60 * 1000;

function untilMidnight(): number {
  const now = new Date();
  const next = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
  return next.getTime() - now.getTime() + 50;
}

function subscribe(notify: () => void): () => void {
  let timer: ReturnType<typeof setTimeout>;
  const wait = () => {
    timer = setTimeout(
      () => {
        notify();
        wait();
      },
      Math.min(OFTEN_MS, untilMidnight()),
    );
  };
  wait();
  document.addEventListener("visibilitychange", notify);
  return () => {
    clearTimeout(timer);
    document.removeEventListener("visibilitychange", notify);
  };
}

/** Which day it is, also in a tab that stays open over midnight. */
export const useToday = (): Day => useSyncExternalStore(subscribe, () => today());
