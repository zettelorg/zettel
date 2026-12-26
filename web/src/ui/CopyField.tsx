import { Field } from "@base-ui/react/field";
import { Check, Copy } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";

import { Button } from "./Button";
import { cx } from "./cx";
import { Icon } from "./Icon";
import { fieldHint, textInput } from "./recipes";
import { FieldFrame } from "./TextField";

export interface CopyFieldProps {
  label: string;
  hideLabel?: boolean;
  /** What to copy: a link or a secret. */
  value: string;
  /**
   * What to show instead of the value, for a line with a secret in it that is to be on the screen
   * only when somebody asks for it: "Authorization: Bearer ztl_pat_…". The button copies the
   * value all the same. Where the browser has no clipboard, the button shows the value, selected,
   * because that is then the only way to copy it.
   */
  shown?: string;
  description?: ReactNode;
  className?: string;
}

type Outcome = "none" | "copied" | "selected";

const outcomeText: Record<Outcome, string> = {
  none: "",
  copied: "Copied",
  selected: "Press Ctrl+C, or Cmd+C on a Mac, to copy.",
};

/** `false` when the browser refuses. It offers no clipboard at all to a page without HTTPS. */
async function copy(value: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(value);
    return true;
  } catch {
    return false;
  }
}

/**
 * Text to take elsewhere, with a button that copies it. The text stays selectable, because the
 * button cannot work over plain HTTP. It then selects the text and says which keys copy it.
 */
export function CopyField({
  label,
  hideLabel,
  value,
  shown,
  description,
  className,
}: CopyFieldProps) {
  const input = useRef<HTMLInputElement>(null);
  const [outcome, setOutcome] = useState<Outcome>("none");
  // Counts the presses that the browser refused: each of them selects the text anew.
  const [refused, setRefused] = useState(0);
  // The value itself is in the field only after a copy that the browser refused.
  const text = outcome === "selected" ? value : (shown ?? value);

  // The field holds the value by the time it is selected. Its focus alone would not do: after the
  // first press the button has the focus, and after the second the field may have it already.
  useEffect(() => {
    if (refused === 0) return;
    input.current?.focus();
    input.current?.select();
  }, [refused]);

  const onCopy = async () => {
    const copied = await copy(value);
    setOutcome(copied ? "copied" : "selected");
    if (!copied) setRefused((times) => times + 1);
  };

  return (
    <div className={cx("flex min-w-0 flex-col gap-1.5", className)}>
      <FieldFrame label={label} hideLabel={hideLabel} description={description}>
        <span className="flex gap-2">
          <Field.Control
            ref={input}
            readOnly
            value={text}
            onFocus={(event) => event.currentTarget.select()}
            className={cx(textInput, "min-w-0 flex-1 font-mono text-xs")}
          />
          <Button
            className="min-h-field"
            iconStart={<Icon icon={outcome === "copied" ? Check : Copy} />}
            onClick={() => void onCopy()}
          >
            {/* Several of these stand below one another, so each says what it copies. */}
            Copy <span className="sr-only">{label}</span>
          </Button>
        </span>
      </FieldFrame>
      <p role="status" className={cx(fieldHint, outcome === "none" && "sr-only")}>
        {outcomeText[outcome]}
      </p>
    </div>
  );
}
