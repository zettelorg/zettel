/** A browser or a system, by what its `User-Agent` contains. The first match counts. */
type Signs = readonly (readonly [RegExp, string])[];

// Edge and Opera also say "Chrome", and all of them say "Safari".
const browsers: Signs = [
  [/\bEdg(?:e|A|iOS)?\//, "Edge"],
  [/\bOPR\//, "Opera"],
  [/\b(?:Firefox|FxiOS)\//, "Firefox"],
  [/\b(?:Chrome|CriOS)\//, "Chrome"],
  [/\bSafari\//, "Safari"],
];

// An iPhone says "like Mac OS X", and Android says "Linux".
const systems: Signs = [
  [/\biPhone\b/, "iPhone"],
  [/\biPad\b/, "iPad"],
  [/\bAndroid\b/, "Android"],
  [/\bCrOS\b/, "ChromeOS"],
  [/\bWindows\b/, "Windows"],
  [/\bMac OS X\b/, "macOS"],
  [/\bLinux\b/, "Linux"],
];

function found(signs: Signs, userAgent: string): string | null {
  return signs.find(([sign]) => sign.test(userAgent))?.[1] ?? null;
}

/**
 * "Firefox on macOS", from what the browser called itself when it signed in. It is a hint for
 * telling one's own devices apart, not a fact: any program can send any name.
 */
export function describeDevice(userAgent: string | null): string {
  const browser = found(browsers, userAgent ?? "");
  const system = found(systems, userAgent ?? "");
  if (system === null) return browser ?? "An unknown browser";
  return `${browser ?? "A browser"} on ${system}`;
}
