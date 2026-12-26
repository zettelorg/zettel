import { Outlet } from "@tanstack/react-router";

import { Switcher, useSwitcherHotkey } from "@/features/switcher";

/**
 * Around every screen of a workspace, below its pages: the quick switcher, which finds a page by
 * its title from anywhere, and the key that opens it.
 */
export function WithSwitcher() {
  useSwitcherHotkey();
  return (
    <>
      <Outlet />
      <Switcher />
    </>
  );
}
