import type { Editor } from "@tiptap/core";
import type { Node } from "@tiptap/pm/model";
import type { Transaction } from "@tiptap/pm/state";
import { type Ref, type RefObject, useCallback, useEffect, useMemo, useRef, useState } from "react";

import { copyText } from "@/lib/clipboard";
import { Button, FormError, Spinner } from "@/ui";

import type { PageDirectory } from "../pages/directory";
import { runAsStep } from "../steps";
import { useCanEdit } from "../useCanEdit";
import { useEditorValue } from "../useEditorValue";
import { replaceMarked, says } from "./apply";
import { goOn, insertBelow } from "./below";
import { takeFocus } from "./focus";
import { type About, placeNow, type Since, sinceOf } from "./followed";
import { onlyWhatIsMeant } from "./meant";
import { Suggested, wordsOf } from "./Suggested";
import type { Suggestion, Wish } from "./talk";
import { nodesOf } from "./toPage";
import { CHANGED, GONE, NOTHING, wishWords } from "./words";

/** What was asked for, and how far it is. */
export interface Asked {
  wish: Wish;
  now: Suggestion;
}

interface OutcomeProps {
  editor: Editor;
  names: PageDirectory | null;
  about: About;
  asked: Asked;
  onStop: () => void;
  onAgain: () => void;
  onOther: () => void;
  onClose: () => void;
}

/** For whoever does not see the card, also while they write on the page. */
const said = ({ is }: Suggestion): string => {
  if (is === "writing") return "Writing a suggestion.";
  const how = is === "whole" ? "The suggestion is there." : "There is no whole suggestion.";
  return `${how} Alt and F10 lead to it.`;
};

/** A suggestion without words or anything else is none: in the place of the text it would only take that away. */
function heardAs(editor: Editor, about: About, now: Suggestion) {
  const nodes = nodesOf(editor.schema, now.blocks);
  if (now.is === "writing" || says(nodes, about.is === "marked" && about.isInTable))
    return { now, nodes };
  const why = now.is === "ended" ? now.why : NOTHING;
  return { now: { is: "ended", blocks: [], why } satisfies Suggestion, nodes: [] };
}

/** What puts the suggestion somewhere: on the page as one step, which closes the card, or on the clipboard. */
function usePutting(
  { editor, names }: Pick<OutcomeProps, "editor" | "names">,
  about: About,
  wish: Wish,
  nodes: readonly Node[],
  onClose: () => void,
) {
  const [copied, setCopied] = useState("");
  const put = (make: (nodes: readonly Node[]) => Transaction | null) => {
    const done = runAsStep(editor, "help", (_state, dispatch) => {
      const tr = make(nodes);
      if (tr === null) return false;
      dispatch?.(tr.scrollIntoView());
      return true;
    });
    if (done) onClose();
  };
  const replace = () =>
    put((all) => {
      const range = placeNow(editor.state, about);
      return range && replaceMarked(editor.state, range, all);
    });
  const below = () =>
    put((all) =>
      insertBelow(
        editor.state,
        placeNow(editor.state, about)?.to ?? editor.state.doc.content.size,
        all,
      ),
    );
  const write = () =>
    put((all) => {
      const range = placeNow(editor.state, about);
      if (range === null) return insertBelow(editor.state, editor.state.doc.content.size, all);
      return wish.task === "continue"
        ? goOn(editor.state, range.from - 1, all)
        : goOnOrBelow(editor, range.from - 1, all);
    });
  const copy = async () => {
    const text = nodes.map((node) => wordsOf(node, names)).join("\n");
    setCopied((await copyText(text)) ? "Copied." : "The browser did not let it be copied.");
  };
  return { replace, below, write, copy, copied };
}

/** A suggestion as it is written, and what becomes of it. Until one of the buttons is pressed nothing is on the page. */
export function Outcome({
  editor,
  names,
  about,
  asked,
  onStop,
  onAgain,
  onOther,
  onClose,
}: OutcomeProps) {
  const { wish } = asked;
  const { now, nodes } = useMemo(
    () => heardAs(editor, about, asked.now),
    [editor, about, asked.now],
  );
  const since = useEditorValue(editor, (state) => sinceOf(state, about));
  const mayEdit = useCanEdit(editor);
  const main = useRef<HTMLButtonElement>(null);
  const suggestion = useRef<HTMLDivElement>(null);
  const stop = useRef<DOMRect | null>(null);
  const isWriting = now.is === "writing";
  const canUse = !isWriting && nodes.length > 0;
  // What was pressed is gone. The keyboard is at the text once that is there, to read it: a key that was meant for "Stop"
  // puts nothing on the page.
  useEffect(
    () => takeFocus(isWriting ? main.current : (suggestion.current ?? main.current)),
    [isWriting],
  );

  const { replace, below, write, copy, copied } = usePutting(
    { editor, names },
    about,
    asked.wish,
    nodes,
    onClose,
  );
  const isMarked = about.is === "marked";
  const canPut = canUse && mayEdit;
  const actions: Actions = {
    // Half of a text in the place of a whole one takes the rest away.
    replace: canPut && now.is === "whole" && isMarked && since !== "gone" ? replace : null,
    insert: canPut ? (isMarked ? below : write) : null,
    copy: canUse ? () => void copy() : null,
    again: onAgain,
    other: onOther,
    discard: onClose,
  };
  return (
    <>
      <p className="truncate text-ink-muted">{wishWords(wish)}</p>
      <span role="status" className="sr-only">
        {said(now)}
      </span>
      <Progress editor={editor} names={names} nodes={nodes} now={now} boxRef={suggestion} />
      {canUse && isMarked && <SinceThen since={since} />}
      {isWriting ? (
        <div className="hp-choices">
          <StopButton buttonRef={main} placeRef={stop} onStop={onStop} />
        </div>
      ) : (
        <Choices
          actions={actions}
          isSame={since === "same"}
          isMarked={isMarked}
          isWhole={now.is === "whole"}
          first={main}
          stopRef={stop}
        />
      )}
      <p role="status" className={copied === "" ? "sr-only" : "text-xs text-ink-muted"}>
        {copied}
      </p>
    </>
  );
}

interface StopButtonProps {
  buttonRef: RefObject<HTMLButtonElement | null>;
  /** Where it was when it went, if a mouse was on it. */
  placeRef: RefObject<DOMRect | null>;
  onStop: () => void;
}

function StopButton({ buttonRef, placeRef, onStop }: StopButtonProps) {
  const isUnderMouse = useRef(false);
  const attach = useCallback(
    (element: HTMLButtonElement | null) => {
      buttonRef.current = element;
      return () => {
        placeRef.current = isUnderMouse.current && element ? element.getBoundingClientRect() : null;
        buttonRef.current = null;
      };
    },
    [buttonRef, placeRef],
  );
  return (
    <Button
      ref={attach}
      onPointerEnter={({ pointerType }) => {
        isUnderMouse.current = pointerType === "mouse";
      }}
      onPointerLeave={() => {
        isUnderMouse.current = false;
      }}
      onClick={onStop}
    >
      Stop
    </Button>
  );
}

/** The text as far as it has come, and why there is no more of it. */
function Progress({
  editor,
  names,
  nodes,
  now,
  boxRef,
}: {
  boxRef: RefObject<HTMLDivElement | null>;
  editor: Editor;
  names: PageDirectory | null;
  nodes: readonly Node[];
  now: Suggestion;
}) {
  const isWriting = now.is === "writing";
  return (
    <>
      {isWriting && nodes.length === 0 && (
        <p className="flex items-center gap-2 text-ink-muted">
          <Spinner size="sm" label={null} /> Writing…
        </p>
      )}
      {nodes.length > 0 && (
        <Suggested
          boxRef={boxRef}
          editor={editor}
          names={names}
          nodes={nodes}
          isWriting={isWriting}
        />
      )}
      {now.is === "ended" && <FormError>{now.why}</FormError>}
    </>
  );
}

/** Says it before anything is replaced: somebody has changed the marked text meanwhile, or it is gone. */
function SinceThen({ since }: { since: Since }) {
  if (since === "same") return null;
  return (
    <p role="alert" className="text-warn">
      {since === "changed" ? CHANGED : GONE}
    </p>
  );
}

/** What can be done with a suggestion that is there. What cannot is not shown. */
interface Actions {
  replace: (() => void) | null;
  insert: (() => void) | null;
  copy: (() => void) | null;
  again: () => void;
  other: () => void;
  discard: () => void;
}

interface ChoicesProps {
  actions: Actions;
  /** Nobody has changed the marked text since. */
  isSame: boolean;
  isMarked: boolean;
  /** All of it came. What ends before that is put nowhere by a key that was meant for something else. */
  isWhole: boolean;
  /** Where the keyboard goes on when there is no text. */
  first: Ref<HTMLButtonElement>;
  /** Where "Stop" was. */
  stopRef: RefObject<DOMRect | null>;
}

function Choices({ actions, isSame, isMarked, isWhole, first, stopRef }: ChoicesProps) {
  const { replace, insert, copy, again, other, discard } = actions;
  const attach = useCallback(
    (element: HTMLDivElement | null) => {
      const place = stopRef.current;
      stopRef.current = null;
      return element && place ? onlyWhatIsMeant(element, place) : undefined;
    },
    [stopRef],
  );
  return (
    <div ref={attach} className="hp-choices">
      {replace !== null && (
        <Button variant={isSame ? "primary" : "outline"} onClick={replace}>
          {isSame ? "Replace" : "Replace all the same"}
        </Button>
      )}
      {insert !== null && (
        <Button variant={isMarked || !isWhole ? "outline" : "primary"} onClick={insert}>
          {isMarked ? "Insert below" : "Insert"}
        </Button>
      )}
      <Button ref={first} onClick={again}>
        Try again
      </Button>
      <Button onClick={other}>Ask for something else</Button>
      {/* On a phone this row begins where "Stop" was. */}
      <span className="hp-row" />
      {copy !== null && <Button onClick={copy}>Copy</Button>}
      <Button variant="ghost" onClick={discard}>
        Discard
      </Button>
    </div>
  );
}

/** Something new takes the place of an empty line, and stands below one that says something. */
function goOnOrBelow(editor: Editor, pos: number, nodes: readonly Node[]): Transaction | null {
  const { state } = editor;
  const block = state.doc.nodeAt(pos);
  return block !== null && block.inlineContent && block.content.size === 0
    ? goOn(state, pos, nodes)
    : insertBelow(state, pos + 1, nodes);
}
