import { Check, Copy } from "lucide-react";
import { useRef, useState } from "react";

import { copyOutcome, copyText, type CopyOutcome } from "@/lib/clipboard";

import { Button, type ButtonVariant } from "./Button";
import { Icon } from "./Icon";
import { TextArea } from "./TextArea";

export interface CopyTextProps {
  /** What the text is, for whoever cannot see it: "Text that was not saved". */
  label: string;
  value: string;
  /** The text was copied: by the button, or by the keys in the box. */
  onCopied?: () => void;
  variant?: ButtonVariant;
}

/** As many lines as the text has, within what a panel has room for. */
const rowsFor = (text: string): number => Math.min(Math.max(text.split("\n").length, 2), 8);

/**
 * Text over several lines to take elsewhere: to read, to select and to copy. The button cannot
 * copy over plain HTTP. It then selects the text and says which keys do, and a copy with those
 * keys counts as one: whoever has to copy before going on is not held where no button can work.
 */
export function CopyText({ label, value, onCopied, variant = "outline" }: CopyTextProps) {
  const box = useRef<HTMLTextAreaElement>(null);
  const [outcome, setOutcome] = useState<CopyOutcome>("none");
  const copied = () => {
    setOutcome("copied");
    onCopied?.();
  };
  const press = async () => {
    if (await copyText(value)) {
      copied();
      return;
    }
    box.current?.select();
    setOutcome("selected");
  };
  return (
    <div className="flex min-w-0 flex-col gap-2">
      <TextArea
        ref={box}
        label={label}
        hideLabel
        readOnly
        dir="auto"
        rows={rowsFor(value)}
        value={value}
        onCopy={copied}
      />
      <div className="flex items-center gap-3">
        <Button
          variant={variant}
          size="sm"
          iconStart={<Icon icon={outcome === "copied" ? Check : Copy} />}
          onClick={() => void press()}
        >
          Copy text
        </Button>
        <p role="status" className="text-xs text-ink-muted">
          {copyOutcome[outcome]}
        </p>
      </div>
    </div>
  );
}
