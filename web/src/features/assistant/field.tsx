import { Square } from "lucide-react";
import { useState, type KeyboardEvent, type Ref } from "react";

import { limits } from "@/api/limits";
import { useWorkspace } from "@/app/session";
import { useFormDraft } from "@/lib/form-draft";
import { Button, FormError, Icon, TextArea } from "@/ui";

export interface FieldProps {
  /** Asks, and is done when the server has taken the question. */
  onAsk: (question: string) => Promise<unknown>;
  /** A question is being answered: it can be stopped, and none can be asked. */
  onStop: (() => void) | null;
  /** A question is on its way to the server. */
  isAsking: boolean;
  /** Why the last question was not taken. */
  problem: string | null;
  ref: Ref<HTMLTextAreaElement>;
}

/** Enter asks, and Shift with Enter begins a new line. Whoever composes a character ends that with Enter. */
const asks = (event: KeyboardEvent): boolean =>
  event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing;

/** Where a question is written. What is in it is kept until the server has it. */
export function Field({ onAsk, onStop, isAsking, problem, ref }: FieldProps) {
  const workspace = useWorkspace();
  const draft = useFormDraft(`ask:${workspace.id}`, (kept) => ({
    question: kept.text("question", ""),
  }));
  const { question } = draft.fields;
  const [isEmpty, setEmpty] = useState(false);
  const isTooLong = Array.from(question).length > limits.assistant_question_chars;
  const error = isTooLong
    ? "This is too long for one question."
    : isEmpty
      ? "Write a question."
      : null;
  const send = () => {
    if (isAsking || onStop !== null || isTooLong) return;
    if (question.trim() === "") {
      setEmpty(true);
      return;
    }
    const asking = onAsk(question.trim());
    draft.storedBy(asking);
    asking.then(
      () => draft.changeFrom((now) => (now.question === question ? { question: "" } : {})),
      // The panel says why, and the words stay.
      () => undefined,
    );
  };
  return (
    <form
      className="grid gap-2 border-t border-line p-3"
      onSubmit={(event) => {
        event.preventDefault();
        send();
      }}
    >
      {problem !== null && <FormError>{problem}</FormError>}
      <TextArea
        ref={ref}
        label="Ask about your pages"
        rows={2}
        value={question}
        error={error}
        onChange={(event) => {
          setEmpty(false);
          draft.change({ question: event.currentTarget.value });
        }}
        onKeyDown={(event) => {
          if (!asks(event)) return;
          event.preventDefault();
          send();
        }}
      />
      <div className="flex justify-end">
        {onStop === null ? (
          <Button type="submit" variant="primary" loading={isAsking}>
            Ask
          </Button>
        ) : (
          <Button iconStart={<Icon icon={Square} />} onClick={onStop}>
            Stop
          </Button>
        )}
      </div>
    </form>
  );
}
