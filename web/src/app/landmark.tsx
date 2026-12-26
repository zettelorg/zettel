import { createContext, use, type ReactNode } from "react";

const InShell = createContext(false);

/** The shell says that it is there, and with it the main area that it draws its screens in. */
export const ShellFrame = InShell;

/**
 * The `main` landmark for a screen that can stand inside the shell or without it, as "not found"
 * does for an unknown address. Inside the shell the screen is in its main area already.
 */
export function Main({ children }: { children: ReactNode }) {
  return use(InShell) ? children : <main className="h-full">{children}</main>;
}
