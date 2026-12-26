import { Outlet } from "@tanstack/react-router";

import { Switcher } from "./Switcher";

/**
 * Around every screen of a workspace, below its pages: what finds a page from any of them. It
 * has no path of its own.
 */
export function FinderLayout() {
  return (
    <>
      <Switcher />
      <Outlet />
    </>
  );
}
