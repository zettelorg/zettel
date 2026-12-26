import { useRender } from "@base-ui/react/use-render";
import { useState } from "react";

import type { TooltipProps } from "@/ui";

import type { LazyFormat } from "./format/lazy";

interface HintProps extends TooltipProps {
  /** What draws tooltips is fetched with the bar for marked text. */
  from: LazyFormat;
}

/**
 * A tooltip around a button of the editor, if what draws tooltips was here when the button was first
 * drawn. It is as it was then for as long as the button is drawn: a tooltip that came later would put
 * another element in the button's place, in the middle of whatever is being done with it. A button
 * says what it is by its name, with or without a tooltip. Like a tooltip, it hands every other prop
 * on to the button, so it can be the trigger of a menu.
 */
export function Hint({ from, content, shortcut, side, align, children, ...passed }: HintProps) {
  const [parts] = useState(() => from.here());
  if (parts === null) return <Bare {...passed}>{children}</Bare>;
  const { Tooltip } = parts;
  return (
    <Tooltip
      {...passed}
      content={content}
      {...(shortcut !== undefined && { shortcut })}
      {...(side !== undefined && { side })}
      {...(align !== undefined && { align })}
    >
      {children}
    </Tooltip>
  );
}

/** The button alone, with what a tooltip would have handed on to it: props, handlers and the ref. */
function Bare({ children, ...passed }: Omit<HintProps, "from" | "content">) {
  return useRender({ render: children, props: passed });
}
