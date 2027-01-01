import { useEffect, useRef, useState } from "react";

import { useFormDraft } from "@/lib/form-draft";
import { Button, TextArea, TextField } from "@/ui";

import { focusStill } from "@/lib/focus";
import { takeFocus } from "./focus";
import type { About } from "./followed";
import type { Wish } from "./talk";
import { CHANGES } from "./words";

interface ChooseProps {
  about: About;
  /** Fulfilled once the server has taken it. */
  ask: (wish: Wish) => Promise<void>;
}

/** What is to be done: one of a few things by a press, a language, or what the person says themselves. */
export function Choose({ about, ask }: ChooseProps) {
  const isNew = about.is === "below";
  const [isTranslating, setTranslating] = useState(false);
  // What was typed is kept until it was asked for, also when the window is loaded anew.
  const draft = useFormDraft(isNew ? "text-help:new" : "text-help:marked", (kept) => ({
    instruction: kept.text("instruction", ""),
    language: kept.text("language", ""),
  }));
  const { instruction, language } = draft.fields;
  const first = useRef<HTMLTextAreaElement>(null);
  const languageField = useRef<HTMLInputElement>(null);
  useEffect(() => takeFocus(first.current), []);
  useEffect(() => {
    if (isTranslating) focusStill(languageField.current);
  }, [isTranslating]);
  const askOwn = () => {
    const wish = instruction.trim();
    if (wish !== "") draft.storedBy(ask({ task: "own", instruction: wish }));
  };
  return (
    <>
      <form
        className="grid gap-2"
        onSubmit={(event) => {
          event.preventDefault();
          askOwn();
        }}
      >
        <TextArea
          ref={first}
          rows={2}
          maxLength={2000}
          label={isNew ? "What should be written here?" : "What should be done with it?"}
          value={instruction}
          onChange={(event) => draft.change({ instruction: event.currentTarget.value })}
          onKeyDown={(event) => {
            if (event.key !== "Enter" || event.shiftKey || event.nativeEvent.isComposing) return;
            event.preventDefault();
            askOwn();
          }}
        />
        <div className="flex justify-end">
          <Button
            type="submit"
            size="sm"
            variant="primary"
            disabled={instruction.trim() === ""}
            focusableWhenDisabled
          >
            Ask
          </Button>
        </div>
      </form>
      <div role="group" aria-label="Or choose" className="hp-choices">
        {isNew ? (
          <Button size="sm" onClick={() => void ask({ task: "continue" })}>
            Continue writing
          </Button>
        ) : (
          <>
            {CHANGES.map(({ task, label }) => (
              <Button key={task} size="sm" onClick={() => void ask({ task })}>
                {label}
              </Button>
            ))}
            <Button
              size="sm"
              aria-expanded={isTranslating}
              onClick={() => setTranslating(!isTranslating)}
            >
              Translate…
            </Button>
          </>
        )}
      </div>
      {isTranslating && (
        <form
          className="flex items-end gap-2"
          onSubmit={(event) => {
            event.preventDefault();
            if (language.trim() !== "")
              draft.storedBy(ask({ task: "translate", language: language.trim() }));
          }}
        >
          <TextField
            ref={languageField}
            label="Into which language?"
            placeholder="French"
            maxLength={60}
            value={language}
            onValueChange={(typed) => draft.change({ language: typed })}
            className="min-w-0 flex-1"
          />
          <Button type="submit" disabled={language.trim() === ""} focusableWhenDisabled>
            Translate
          </Button>
        </form>
      )}
    </>
  );
}
