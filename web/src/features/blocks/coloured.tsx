import { type ReactNode, type RefObject, useEffect, useMemo, useRef, useState } from "react";

import { colours } from "@/ui/shown/code/colours";
import type { Grammar } from "@/ui/shown/code/languages";
import { readBy, tokenClass } from "@/ui/shown/code/read";
import type { Token } from "@/ui/shown/code/tokens";
import { watchNear } from "@/ui/shown/near";

import { CodeLeaf, type LeafProps } from "./leaves";

/** The pieces that came for one piece of code. They are no other code's. */
interface Read {
  grammar: Grammar;
  code: string;
  /** `null` if there are none to be had. */
  tokens: readonly Token[] | null;
}

/** Whether the element is near the screen, as far as the browser has said. */
function useNear(place: RefObject<Element | null>): boolean {
  const [isNear, setNear] = useState(false);
  useEffect(() => {
    const element = place.current;
    if (element === null) return undefined;
    const near = watchNear(element, (_element, now) => setNear(now));
    near.watch(element);
    return near.stop;
  }, [place]);
  return isNear;
}

/**
 * The pieces of the code, once the worker that reads it has answered. It is a file of its own, which
 * only a text with code in a language that it knows asks for, and only when the code is near the screen: a page can
 * have hundreds of blocks, and each of their pieces is an element. Without an answer, as when the
 * connection is gone or the code takes too long to read, there are none, and nothing is said: the
 * code is all there.
 */
function useTokens(
  grammar: Grammar | null,
  code: string,
  isNear: boolean,
): readonly Token[] | null {
  const [read, setRead] = useState<Read | null>(null);
  const isRead = read !== null && read.grammar === grammar && read.code === code;
  const wanted = isNear && !isRead ? grammar : null;
  useEffect(() => {
    if (wanted === null) return undefined;
    let isOver = false;
    const asked = colours(wanted, code);
    void asked.colours.then((tokens) => {
      if (!isOver) setRead({ grammar: wanted, code, tokens });
    });
    return () => {
      isOver = true;
      asked.drop();
    };
  }, [wanted, code]);
  return isRead ? read.tokens : null;
}

/** The code with each of its pieces in an element of its kind. Nothing of it is ever read as markup. */
function pieces(code: string, tokens: readonly Token[]): ReactNode[] {
  const drawn: ReactNode[] = [];
  let at = 0;
  for (const { from, to, kind } of tokens) {
    if (from > at) drawn.push(code.slice(at, from));
    drawn.push(
      <span key={from} className={tokenClass(kind)}>
        {code.slice(from, to)}
      </span>,
    );
    at = to;
  }
  if (at < code.length) drawn.push(code.slice(at));
  return drawn;
}

/**
 * Code in the colours that the editor draws it in, by the same grammars and the same rule for what
 * is read at all. Code that is not read, and all code until its pieces have come, is as it was
 * typed: the same text in the same place, so nothing moves when the colours come.
 */
function useColoured(language: string | null, code: string, isNear: boolean): ReactNode {
  const tokens = useTokens(readBy(language, code.length), code, isNear);
  return useMemo(() => (tokens === null ? code : pieces(code, tokens)), [tokens, code]);
}

/** Code as it was typed, in the colours that the editor gives it. */
export function Coloured({ content, sources }: LeafProps<"code">) {
  const place = useRef<HTMLDivElement>(null);
  const code = useColoured(content.language, content.text, useNear(place));
  return (
    <div ref={place} className="flex min-w-0 flex-1">
      <CodeLeaf content={content} sources={sources} code={code} />
    </div>
  );
}
