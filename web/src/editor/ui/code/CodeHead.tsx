import type { Editor } from "@tiptap/core";
import { WrapText } from "lucide-react";
import { useEffect, useRef } from "react";

import { Button, IconButton, Select, type SelectOption, Tooltip } from "@/ui";

import { focusText } from "../../focusText";
import type { BlockPartProps } from "../blocks/portals";
import { AS_HTML, MERMAID } from "../../schema/codeBlock";
import { useCanEdit } from "../useCanEdit";
import { CopyCode } from "./CopyCode";
import { isWrapped, longLinesOf, WRAP_LINES } from "./longLines";
import { isTooLong, WHY_PLAIN } from "@/ui/shown/code/plain";
import { LANGUAGES, languageOf } from "@/ui/shown/code/languages";

/** Stands for "no language" in the list, which cannot hold a value that is none. */
const PLAIN = "plaintext";

/** What other programs write for code in no language. */
const PLAIN_NAMES: readonly unknown[] = [null, "", PLAIN, "plain", "text", "txt"];

const KNOWN: readonly SelectOption<string>[] = [
  { value: PLAIN, label: "Plain text" },
  ...LANGUAGES.map(({ name, label }) => ({ value: name, label })),
  // It has no grammar: such a block shows the diagram.
  { value: MERMAID, label: "Mermaid" },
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
  const showResult = () => {
    setAttribute("view", "view", AS_HTML);
    // This head and the button go. The caret is where it was.
    focusText(editor);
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
      {isTooLong(node.attrs["language"], node.content.size) && (
        <span className="truncate text-xs" title={WHY_PLAIN.long}>
          {WHY_PLAIN.long}
        </span>
      )}
      {mayEdit && value === AS_HTML && (
        <Button size="sm" variant="ghost" onClick={showResult}>
          Show result
        </Button>
      )}
      {mayEdit && (
        <Tooltip content={WRAP_LINES}>
          <IconButton
            icon={WrapText}
            label={WRAP_LINES}
            pressed={isWrapped(node)}
            onClick={(event) => {
              setAttribute("longLines", "longLines", longLinesOf(!isWrapped(node)));
              // Whoever pressed it with the mouse goes on writing.
              if (event.detail > 0) focusText(editor);
            }}
          />
        </Tooltip>
      )}
      <CopyCode editor={editor} code={node.textContent} onSelect={onSelect} />
    </div>
  );
}
