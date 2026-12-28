/** `$` or `jQuery` as a name of its own that is called or asked for something. */
const JQUERY = /(?<![\w$.{])(?:\$|jQuery)\s*[(.]/;

const HAS_SCRIPT = /<script/i;

/** Whether the source counts on jQuery being there, as other programs have it. */
export const usesJquery = (html: string): boolean => HAS_SCRIPT.test(html) && JQUERY.test(html);

/**
 * The libraries a source is given, as their text: the frame it runs in cannot load any by itself.
 * Without a connection it runs without them.
 */
export async function librariesFor(html: string): Promise<readonly string[]> {
  if (!usesJquery(html)) return [];
  try {
    const { default: jquery } = await import("jquery/dist/jquery.min.js?raw");
    return [jquery];
  } catch {
    return [];
  }
}
