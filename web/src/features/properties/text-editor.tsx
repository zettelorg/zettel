import {
  useEffect,
  useEffectEvent,
  useId,
  useRef,
  useState,
  type FocusEvent,
  type KeyboardEvent,
} from "react";

import type { PropertyValue } from "@/api/types";
import { cx } from "@/ui";

import { focusStill } from "@/lib/focus";
import type { Onward } from "./editing";
import { plainText } from "./format";
import type { Read } from "./read";
import { useGone } from "./use-gone";

export interface TextEditorProps {
  value: PropertyValue | null;
  start: string | null;
  label: string;
  /** Whether a text can have several lines. */
  lines: "one" | "several";
  align?: "start" | "end";
  mode?: "text" | "decimal" | "url";
  read: (text: string) => Read;
  onTyped: (text: string | null) => void;
  onSave: (next: PropertyValue | null) => void;
  onWrong: (typed: string, why: string) => void;
  onGone: () => void;
  onEnd: (onward: Onward) => void;
}

/**
 * The field for whatever is written: it lies over its cell, begins as large as that, and grows with the text. Enter and Tab
 * store the text and go on, Escape gives it up, and leaving the field stores it too. A text that is no such value is not
 * stored: the field says why and stays, and if the person goes all the same, `onWrong` has it. A field that was only opened
 * changes nothing: what it shows can be older than what is on its way. Nor does one that a letter has opened over a value and that is
 * empty again: whoever takes a value away has seen it.
 */
export function TextEditor({
  value,
  start,
  label,
  lines,
  align = "start",
  mode = "text",
  read,
  onTyped,
  onSave,
  onWrong,
  onGone,
  onEnd,
}: TextEditorProps) {
  const [text, setText] = useState(() => start ?? plainText(value));
  const [why, setWhy] = useState<string | null>(null);
  // Whoever ends it with a key makes it go, and a field that goes loses the focus: that is no second end.
  const isOver = useRef(false);
  // The letter that opened the field is typed already.
  const [isTouched, setTouched] = useState(start !== null);
  const whyId = useId();
  useGone(onGone);
  const begin = useEffectEvent(() => {
    if (start !== null && start !== "") onTyped(start);
  });
  useEffect(() => begin(), []);

  const type = (typed: string) => {
    setText(typed);
    setTouched(true);
    setWhy(null);
    onTyped(typed);
  };
  /** Whether the text was a value. */
  const save = (): string | null => {
    if (!isTouched) return null;
    if (start !== null && text.trim() === "") {
      onTyped(null);
      return null;
    }
    const answer = read(text);
    if (answer.is === "value") {
      onSave(answer.value);
      return null;
    }
    return answer.is === "wrong" ? answer.why : "There is no such option.";
  };
  const end = (onward: Onward) => {
    const wrong = save();
    setWhy(wrong);
    if (wrong !== null) return;
    isOver.current = true;
    onEnd(onward);
  };
  const leave = ({ target }: FocusEvent) => {
    if (isOver.current) return;
    isOver.current = true;
    const wrong = save();
    if (wrong !== null) onWrong(text, wrong);
    // Another window has the keyboard for a while. It comes back to where the field was.
    onEnd(document.activeElement === target ? "stay" : "away");
  };
  const onKeyDown = (event: KeyboardEvent) => {
    event.stopPropagation();
    if (event.nativeEvent.isComposing) return;
    if (event.key === "Escape") {
      event.preventDefault();
      isOver.current = true;
      onTyped(null);
      onEnd("stay");
    } else if (event.key === "Tab") {
      event.preventDefault();
      end(event.shiftKey ? "before" : "next");
    } else if (
      event.key === "Enter" &&
      !(lines === "several" && (event.shiftKey || event.altKey))
    ) {
      event.preventDefault();
      end("down");
    }
  };
  return (
    <div className="absolute inset-x-0 top-0 z-10 grid min-h-full min-w-44 rounded-xs bg-canvas shadow-md outline-2 outline-accent-text">
      <textarea
        // It is there because somebody has opened it.
        ref={(field) => {
          if (field === null || document.activeElement === field || isOver.current) return;
          focusStill(field);
          field.setSelectionRange(field.value.length, field.value.length);
        }}
        rows={1}
        dir="auto"
        aria-label={label}
        aria-invalid={why !== null}
        aria-describedby={why === null ? undefined : whyId}
        inputMode={mode}
        spellCheck={mode === "text"}
        value={text}
        onChange={(event) => type(event.target.value)}
        onBlur={leave}
        onKeyDown={onKeyDown}
        className={cx(
          "col-start-1 row-start-1 resize-none overflow-hidden bg-transparent px-2.5 py-2 text-sm wrap-anywhere whitespace-pre-wrap outline-none pointer-coarse:text-body",
          align === "end" && "text-right tabular-nums",
        )}
      />
      {/* The same text, which gives the field its height. */}
      <span
        aria-hidden="true"
        dir="auto"
        className="invisible col-start-1 row-start-1 px-2.5 py-2 text-sm wrap-anywhere whitespace-pre-wrap pointer-coarse:text-body"
      >
        {text}{" "}
      </span>
      {why !== null && (
        <p id={whyId} role="alert" className="px-2.5 pb-2 text-xs text-danger">
          {why}
        </p>
      )}
    </div>
  );
}
