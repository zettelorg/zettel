import type { Editor } from "@tiptap/core";
import { type RefObject, useEffect, useRef, useState } from "react";

import type { BlockId } from "@/api/types";
import { showToast } from "@/ui";

import { focusText } from "./focusText";
import { type Left, leftAt } from "./caretLeft";
import { leadTo } from "./mentionShown";
import type { Body } from "./session/session";
import type { BlockUiOptions } from "./ui";
import { isTouch } from "./ui/floating";

interface Leading {
  /** The mention in the address of the page. */
  mention: BlockId | null;
  /** Whether the person may write on the page. */
  writes: boolean;
  /** What the editor was made of: with another one it is another editor. */
  body: Body;
  around: BlockUiOptions;
}

/**
 * Leads the person to the mention in the address, once for each address that names another one. The
 * text can get another document later, while they read somewhere else.
 *
 * Whoever may write gets the caret behind it and the keyboard with it, as soon as the text takes
 * typing. On a touch screen that would open the keyboard over what they came to read, and whoever
 * may only read has no caret. They are told in words where they are, which is what this returns.
 */
export function useLed(
  editor: RefObject<Editor | null>,
  left: RefObject<Left | null>,
  { mention, writes, body, around }: Leading,
): string {
  const led = useRef<BlockId | null>(null);
  const takesKeys = useRef(writes);
  const [said, setSaid] = useState("");
  useEffect(() => {
    takesKeys.current = writes && !isTouch();
  }, [writes]);
  useEffect(() => {
    const now = editor.current;
    if (now === null || mention === led.current) return undefined;
    if (mention === null) {
      led.current = null;
      return undefined;
    }
    return leadTo(now, mention, {
      shown: (line) => {
        led.current = mention;
        if (!takesKeys.current) setSaid(`You are mentioned here: ${line}`);
        else if (now.isEditable) focusText(now);
        else left.current = leftAt(now);
      },
      gone: () => {
        led.current = mention;
        showToast({ title: "This mention is no longer in the text." });
      },
    });
  }, [editor, left, mention, body, around]);
  return said;
}
