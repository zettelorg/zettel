import { createLink } from "@tanstack/react-router";
import type { ComponentProps } from "react";

function Anchor({ children, ...props }: ComponentProps<"a">) {
  return <a {...props}>{children}</a>;
}

/** A link to a screen of the app, drawn by whoever uses it. */
export const PageLink = createLink(Anchor);
