import type { Editor } from "@tiptap/core";
import { Check, Copy } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { IconButton, Select, type SelectOption, Tooltip } from "@/ui";

import type { BlockPartProps } from "../blocks/portals";
import { useCanEdit } from "../useCanEdit";
import { LANGUAGES, languageOf } from "./languages";

/** Stands for "no language" in the list, which cannot hold a value that is none. */
const PLAIN = "plaintext";

/** What other programs write for code in no language. */
const PLAIN_NAMES: readonly unknown[] = [null, "", PLAIN, "plain", "text", "txt"];

const KNOWN: readonly SelectOption<string>[] = [
  { value: PLAIN, label: "Plain text" },
  ...LANGUAGES.map(({ name, label }) => ({ value: name, label })),
];

/** The list, and the entry for what the block says. A language without a grammar keeps its name. */
function choices(stored: unknown): { options: readonly SelectOption<string>[]; value: string } {
  const known = languageOf(stored);
  if (known) return { options: KNOWN, value: known.name };
  if (typeof stored !== "string" || PLAIN_NAMES.includes(stored)) {
    return { options: KNOWN, value: PLAIN };
  }
  return { options: [...KNOWN, { value: stored, label: stored }], value: stored };
}

type Outcome = "none" | "copied" | "selected" | "refused";

const SAID: Record<Outcome, string> = {
  none: "",
  copied: "Copied",
  selected: "Press Ctrl+C, or Cmd+C on a Mac, to copy.",
  refused: "Not copied",
};

/** The outcomes that are said on screen: they ask the person to do something. */
const SHOWN: readonly Outcome[] = ["selected", "refused"];

/** How long the button says what it did. */
const SAID_FOR = 2000;

/** `false` when the browser refuses. It offers no clipboard at all to a page without HTTPS. */
async function copy(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

interface CopyCodeProps {
  editor: Editor;
  code: string;
  /** Selects the code in the page, for the keys that copy when the button cannot. */
  onSelect: () => void;
}

/** Where the person is: what the page reads, what is marked in it, and what has the focus. */
function placeOf(editor: Editor) {
  const { doc, selection } = editor.state;
  return { doc, selection, focus: document.activeElement };
}

type Place = ReturnType<typeof placeOf>;

/**
 * Whether the person is where they were at the click: the page reads the same and the same is
 * marked in it. The focus says little: after the click it goes back to the text by itself. Only in
 * a field outside the text is it somebody's new place of work.
 */
function isStill(editor: Editor, before: Place): boolean {
  const now = placeOf(editor);
  const { focus } = now;
  const isElsewhere =
    focus !== null &&
    focus !== before.focus &&
    focus !== document.body &&
    !editor.view.dom.contains(focus);
  return now.doc === before.doc && now.selection.eq(before.selection) && !isElsewhere;
}

function CopyCode({ editor, code, onSelect }: CopyCodeProps) {
  const [outcome, setOutcome] = useState<Outcome>("none");
  useEffect(() => {
    if (outcome === "none") return;
    const timer = setTimeout(() => setOutcome("none"), SAID_FOR);
    return () => clearTimeout(timer);
  }, [outcome]);
  const onCopy = async () => {
    const before = placeOf(editor);
    if (await copy(code)) {
      setOutcome("copied");
      return;
    }
    // The refusal can come late. Somebody who has typed on, moved the caret or gone elsewhere keeps
    // their place: code that is marked under them would be replaced by the next letter.
    const isStillThere = isStill(editor, before);
    if (isStillThere) onSelect();
    setOutcome(isStillThere ? "selected" : "refused");
  };
  return (
    <>
      <span role="status" className={SHOWN.includes(outcome) ? "text-xs" : "sr-only"}>
        {SAID[outcome]}
      </span>
      <Tooltip content="Copy code">
        <IconButton
          icon={outcome === "copied" ? Check : Copy}
          label="Copy code"
          onClick={() => void onCopy()}
        />
      </Tooltip>
    </>
  );
}

export interface CodeHeadProps extends BlockPartProps {
  editor: Editor;
  onSelect: () => void;
  /** Gives the keyboard back to the code. */
  onCode: () => void;
}

/** What stands above the code: its language, which is one attribute of the block, and a way to copy it. */
export function CodeHead({ node, editor, setAttribute, onSelect, onCode }: CodeHeadProps) {
  const { options, value } = choices(node.attrs["language"]);
  // Somebody who may only read the page sees the language, and can still copy the code.
  const mayEdit = useCanEdit(editor);
  const list = useRef<HTMLButtonElement>(null);
  const justChose = useRef(false);
  // The list gives the keyboard to its button when it closes, which can be a moment after the
  // choice. Right after a choice the button hands it on to the code.
  useEffect(() => {
    const button = list.current;
    const handOn = () => {
      if (justChose.current) onCode();
    };
    button?.addEventListener("focus", handOn);
    return () => button?.removeEventListener("focus", handOn);
  }, [onCode]);
  const choose = (next: string) => {
    // Asked before the change is written: the list closes with it.
    const isFromList = list.current?.getAttribute("aria-expanded") === "true";
    if (next !== value) setAttribute("language", "language", next === PLAIN ? null : next);
    // The list would give the keyboard to its button, where every letter picks another language.
    // Whoever chose one goes on writing code. A letter typed on the button itself stays there.
    if (!isFromList) return;
    justChose.current = true;
    onCode();
    requestAnimationFrame(() => {
      justChose.current = false;
      if (!editor.isDestroyed) onCode();
    });
  };
  return (
    <div className="flex items-center gap-2 pt-1.5 pr-2 pl-2 font-sans text-ink-muted">
      <Select
        ref={list}
        label="Language"
        hideLabel
        variant="ghost"
        className="mr-auto"
        options={options}
        value={value}
        disabled={!mayEdit}
        onValueChange={choose}
      />
      <CopyCode editor={editor} code={node.textContent} onSelect={onSelect} />
    </div>
  );
}
