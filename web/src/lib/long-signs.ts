/**
 * The signs that the font for code joins with what is beside them, such as `=>` and `!=`, by the measure of Chromium:
 * it takes longer for a run of any of them.
 */
const JOINED = "!#$%&*+-./:;<=>?\\^_|~";

/** So many of them in a row are a picture or a mistake, and no sign that somebody reads as one. */
export const LONG_RUN = 400;

/**
 * Whether the code has a very long run of signs that its font joins. Where lines are broken, Chromium shapes all that is left
 * of such a run again for each line: 20,000 times `<` took it seven seconds, and under a millisecond without the
 * joining. So code like that is drawn without where it is only read, and all other
 * code as the font means it. The editor joins no signs at all: ProseMirror turns that off for the text of a page.
 */
export function hasLongSigns(code: string): boolean {
  const isJoined = (at: number): boolean => at < code.length && JOINED.includes(code.charAt(at));
  // A run as long as that has one of these places in it, so the rest is not looked at.
  for (let at = LONG_RUN - 1; at < code.length; at += LONG_RUN) {
    if (!isJoined(at)) continue;
    let from = at;
    while (from > 0 && isJoined(from - 1)) from -= 1;
    let to = at + 1;
    while (to - from < LONG_RUN && isJoined(to)) to += 1;
    if (to - from >= LONG_RUN) return true;
  }
  return false;
}
