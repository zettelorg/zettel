import { Field } from "@base-ui/react/field";
import { Check, Copy } from "lucide-react";
import { useRef, useState, type ReactNode } from "react";

import { Button } from "./Button";
import { cx } from "./cx";
import { Icon } from "./Icon";
import { controlField, fieldHint } from "./recipes";
import { FieldFrame } from "./TextField";

export interface CopyFieldProps {
  label: string;
  hideLabel?: boolean;
  /** What to copy: a link or a secret. */
  value: string;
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
export function CopyField({ label, hideLabel, value, description, className }: CopyFieldProps) {
  const input = useRef<HTMLInputElement>(null);
  const [outcome, setOutcome] = useState<Outcome>("none");

  const onCopy = async () => {
    const copied = await copy(value);
    if (!copied) input.current?.focus();
    setOutcome(copied ? "copied" : "selected");
  };

  return (
    <div className={cx("flex min-w-0 flex-col gap-1.5", className)}>
      <FieldFrame label={label} hideLabel={hideLabel ?? false} description={description}>
        <span className="flex gap-2">
          <Field.Control
            ref={input}
            readOnly
            value={value}
            onFocus={(event) => event.currentTarget.select()}
            className={cx(
              controlField,
              "h-[calc(var(--control-h)+4px)] min-w-0 flex-1 px-2.5 font-mono text-xs",
            )}
          />
          <Button
            className="h-[calc(var(--control-h)+4px)]"
            iconStart={<Icon icon={outcome === "copied" ? Check : Copy} />}
            onClick={() => void onCopy()}
          >
            Copy
          </Button>
        </span>
      </FieldFrame>
      <p role="status" className={cx(fieldHint, outcome === "none" && "sr-only")}>
        {outcomeText[outcome]}
      </p>
    </div>
  );
}
