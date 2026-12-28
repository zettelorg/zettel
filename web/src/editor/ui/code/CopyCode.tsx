import type { Editor } from "@tiptap/core";
import { Check, Copy } from "lucide-react";
import { useEffect, useState } from "react";

import { IconButton, Tooltip } from "@/ui";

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

export interface CopyCodeProps {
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

/** The button that copies code, and says so. */
export function CopyCode({ editor, code, onSelect }: CopyCodeProps) {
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
