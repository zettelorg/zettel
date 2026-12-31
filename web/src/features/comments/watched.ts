import { useEffect } from "react";

import { outbox } from "./outbox";

/** What becomes of the comment that is kept under that name is shown here: nobody has to say it elsewhere. */
export function useWatched(draft: string | null): void {
  useEffect(() => (draft === null ? undefined : outbox.watch(draft)), [draft]);
}
