import { lazy, Suspense, useEffect, useState, useSyncExternalStore } from "react";

import type { WorkspaceSummary } from "@/api/types";
import { quickOpen } from "@/lib/quick-open";

// With the switcher of a workspace, and loaded when its key is first pressed out here.
const AwaySwitcher = lazy(async () => ({
  default: (await import("@/features/switcher")).AwaySwitcher,
}));

/**
 * The quick switcher on a screen outside any workspace, as the account's and the server's are.
 * It finds the pages of the workspace the person used last, over the screen as it is: what was
 * typed into the screen stays, and the app goes somewhere only once something is chosen. Nothing
 * of it is loaded before its key is pressed. Somebody who is in no workspace has nothing to find.
 */
export function AwayFinder({ workspace }: { workspace: WorkspaceSummary | undefined }) {
  const { open } = useSyncExternalStore(quickOpen.subscribe, quickOpen.get);
  // Once asked for it stays, with the titles it has read, until the screen is left.
  const [asked, setAsked] = useState(false);
  if (open && !asked) setAsked(true);
  useEffect(() => {
    if (open && workspace === undefined) quickOpen.close();
  }, [open, workspace]);
  if (!asked || workspace === undefined) return null;
  return (
    <Suspense>
      <AwaySwitcher key={workspace.id} workspace={workspace} />
    </Suspense>
  );
}
