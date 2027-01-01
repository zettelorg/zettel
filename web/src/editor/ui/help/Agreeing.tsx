import { useEffect, useRef, useState, useSyncExternalStore } from "react";

import { Button, FormError } from "@/ui";

import { takeFocus } from "./focus";
import type { TextHelp } from "./talk";

const LOST = "This could not be loaded. Try again in a moment.";

/** What is sent and where, before anything is. */
export function Agreeing({ help }: { help: TextHelp }) {
  const standing = useSyncExternalStore(help.subscribe, help.standing);
  const [problem, setProblem] = useState<string | null>(null);
  const [isBusy, setBusy] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  useEffect(() => takeFocus(button.current), []);
  if (standing.is !== "asks") return null;
  const agree = async () => {
    setBusy(true);
    setProblem(await help.agree().catch(() => LOST));
    setBusy(false);
  };
  return (
    <>
      <p className="font-semibold">Before you ask</p>
      <p className="text-pretty text-ink-muted">
        The text that you mark goes to {standing.host}, to the model {standing.model}, each time
        that you ask. For something new it is the title of this page and a little of what stands
        before your caret. {standing.whose} Nothing is sent before.
      </p>
      {problem !== null && <FormError>{problem}</FormError>}
      <div>
        <Button ref={button} variant="primary" loading={isBusy} onClick={() => void agree()}>
          I agree
        </Button>
      </div>
    </>
  );
}
