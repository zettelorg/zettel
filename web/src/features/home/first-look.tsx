import { useId, useState } from "react";

import { ownSpace } from "@/api/spaces";
import type { Space } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import { readStored, writeStored } from "@/lib/storage";
import { Button } from "@/ui";

const READ = "first-look-read";
/** Whoever has opened more pages than this here has seen where they are. The server knows it on every device. */
const FEW_PAGES = 2;

export interface FirstLookProps {
  spaces: readonly Space[];
  /** How many pages the person has opened in this workspace, or `undefined` until that is known. */
  opened: number | undefined;
}

/**
 * Where pages are, for somebody who has just come to a workspace. It goes for good once it was read, or once they have
 * opened a few pages. A guest has no spaces, only the pages that were shared with them.
 */
export function FirstLook({ spaces, opened }: FirstLookProps) {
  const { name, role } = useWorkspace();
  const me = useMe().user_id;
  const heading = useId();
  const [read, setRead] = useState(() => readStored(READ) !== null);
  if (read || role === "guest" || opened === undefined || opened > FEW_PAGES) return null;
  const done = () => {
    writeStored(READ, "yes");
    setRead(true);
  };
  return (
    <section
      aria-labelledby={heading}
      className="mt-6 grid gap-2 rounded-md bg-sunken px-4 py-3.5 text-base text-pretty"
    >
      <h2 id={heading} className="text-sm font-semibold">
        Where pages go
      </h2>
      <p>
        <strong className="font-semibold">Spaces</strong> are sections of {name}, one for each
        topic. Whoever can open a space can open its pages.
      </p>
      {ownSpace(spaces, me) !== undefined && (
        <p>
          <strong className="font-semibold">Private</strong> is for your own pages. Nobody else can
          open them, unless you share one.
        </p>
      )}
      <div>
        <Button size="sm" onClick={done}>
          Got it
        </Button>
      </div>
    </section>
  );
}
