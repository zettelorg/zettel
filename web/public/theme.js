// Sets the theme before the first paint: the saved choice, or else the system's. index.html loads
// this file in its head as a classic script, which the browser waits for, so no page starts in the
// other theme. It is a file because the server's Content-Security-Policy forbids inline scripts.
// src/ui/theme.ts takes over from here; tooling/theme.test.ts keeps the two in step.
{
  // First, so that it stands when the browser blocks storage and reading it throws.
  let dark = matchMedia("(prefers-color-scheme: dark)").matches;
  try {
    const saved = localStorage.getItem("zettel.theme");
    if (saved === "dark" || saved === "light") dark = saved === "dark";
  } catch {
    // Storage is blocked: follow the system.
  }
  document.documentElement.dataset["theme"] = dark ? "dark" : "light";
  // The bar of the system above the page has the page's colour: --canvas in tokens.css.
  const bar = document.querySelector('meta[name="theme-color"]');
  if (bar) bar.setAttribute("content", dark ? "#1c1b1a" : "#ffffff");
}
