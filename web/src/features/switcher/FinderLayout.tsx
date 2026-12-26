import { Outlet } from "@tanstack/react-router";

import { FavouritesSection } from "@/features/home";

import { Switcher } from "./Switcher";

/**
 * Around every screen of a workspace, below its pages: what finds a page from any of them, and
 * the person's favourites in the sidebar. It has no path of its own.
 */
export function FinderLayout() {
  return (
    <>
      <Switcher />
      <FavouritesSection />
      <Outlet />
    </>
  );
}
