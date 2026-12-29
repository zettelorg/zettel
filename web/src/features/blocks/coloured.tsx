import { type ReactNode, useEffect, useMemo, useState } from "react";

import { colours } from "@/ui/shown/code/colours";
import type { Grammar } from "@/ui/shown/code/languages";
import { readBy, tokenClass } from "@/ui/shown/code/read";
import type { Token } from "@/ui/shown/code/tokens";

import { CodeLeaf, type LeafProps } from "./leaves";

/** The pieces that came for one piece of code. They are no other code's. */
interface Read {
  grammar: Grammar;
  code: string;
  tokens: readonly Token[];
}

/**
 * The pieces of the code, once the worker that reads it has answered. It is a file of its own, which
 * only a text with code in a language that it knows asks for. Without an answer, as when the
 * connection is gone or the code takes too long to read, there are none, and nothing is said: the
 * code is all there.
 */
function useTokens(grammar: Grammar | null, code: string): readonly Token[] | null {
  const [read, setRead] = useState<Read | null>(null);
  useEffect(() => {
    if (grammar === null) return undefined;
    let isOver = false;
    const asked = colours(grammar, code);
    void asked.colours.then((tokens) => {
      if (!isOver && tokens !== null) setRead({ grammar, code, tokens });
    });
    return () => {
      isOver = true;
      asked.drop();
    };
  }, [grammar, code]);
  return read !== null && read.grammar === grammar && read.code === code ? read.tokens : null;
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
function useColoured(language: string | null, code: string): ReactNode {
  const tokens = useTokens(readBy(language, code.length), code);
  return useMemo(() => (tokens === null ? code : pieces(code, tokens)), [tokens, code]);
}

/** Code as it was typed, in the colours that the editor gives it. */
export function Coloured({ content, sources }: LeafProps<"code">) {
  const code = useColoured(content.language, content.text);
  return <CodeLeaf content={content} sources={sources} code={code} />;
}
