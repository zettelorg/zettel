/** The fonts that hold emoji, on the systems that have them. */
const fonts =
  "'Apple Color Emoji', 'Noto Color Emoji', 'Twemoji Mozilla', 'Segoe UI Emoji', 'Segoe UI Symbol', sans-serif";

const SIZE = 2;

type Pixels = Uint8ClampedArray;

/** `emoji` painted in a colour, as the device paints it. */
function painted(context: CanvasRenderingContext2D, emoji: string, colour: string): Pixels {
  context.clearRect(0, 0, SIZE, SIZE);
  context.fillStyle = colour;
  context.fillText(emoji, 0, 0);
  return context.getImageData(0, 0, SIZE, SIZE).data;
}

/**
 * Whether this device draws `emoji` as one picture. A picture has colours of its own, so it looks
 * the same whatever colour it is painted in; the box that stands for a missing one does not, and
 * an emoji the font puts together from two it knows is wider than one. `false` too where nothing
 * can be painted at all.
 */
export function draws(emoji: string): boolean {
  try {
    const context = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
    if (context === null) return false;
    context.canvas.width = SIZE;
    context.canvas.height = SIZE;
    context.font = `${SIZE}px ${fonts}`;
    context.textBaseline = "middle";
    if (context.measureText(emoji).width >= SIZE * 2) return false;
    const blue = painted(context, emoji, "#00f");
    const red = painted(context, emoji, "#f00");
    return blue.every((value, at) => value === red[at]) && blue.some((value) => value !== 0);
  } catch {
    return false;
  }
}
