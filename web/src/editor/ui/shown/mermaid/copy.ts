import { showToast } from "@/ui";
import { addressOf, type Drawing } from "@/ui/shown/diagram";

/** Twice as many dots as the picture is large, for a screen with fine ones, and no more than fit. */
const SCALE = 2;
const MOST_DOTS = 8192;

async function toPng(drawing: Drawing): Promise<Blob> {
  const image = new Image();
  image.src = addressOf(drawing);
  await image.decode();
  const { width, height } = drawing;
  const scale = Math.min(SCALE, MOST_DOTS / Math.max(width, height));
  const canvas = document.createElement("canvas");
  canvas.width = Math.ceil(width * scale);
  canvas.height = Math.ceil(height * scale);
  const context = canvas.getContext("2d");
  if (!context) throw new Error("There is nothing to draw on");
  // Most programs would show no ground as black.
  context.fillStyle = getComputedStyle(document.documentElement).getPropertyValue("--canvas");
  context.fillRect(0, 0, canvas.width, canvas.height);
  context.drawImage(image, 0, 0, canvas.width, canvas.height);
  return new Promise((resolve, reject) => {
    canvas.toBlob((blob) => {
      if (blob) resolve(blob);
      else reject(new Error("The picture is empty"));
    }, "image/png");
  });
}

function save(blob: Blob, name: string): void {
  const link = document.createElement("a");
  link.href = URL.createObjectURL(blob);
  link.download = name;
  link.click();
  // The browser has read it by then.
  setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
}

interface Copied {
  done: string;
  file: string;
  blob: () => Promise<Blob>;
  write: (blob: Promise<Blob>) => Promise<void>;
}

/** Copies, or saves a file where the browser refuses: it offers no clipboard to a page without HTTPS. */
async function copy({ done, file, blob, write }: Copied): Promise<void> {
  const made = blob();
  try {
    await write(made);
    showToast({ title: done, tone: "success" });
  } catch {
    try {
      save(await made, file);
      showToast({ title: `Saved as ${file}: this browser cannot copy it here` });
    } catch {
      showToast({ title: "The diagram could not be copied", tone: "danger" });
    }
  }
}

export const copySvg = (drawing: Drawing): Promise<void> =>
  copy({
    done: "SVG copied",
    file: "diagram.svg",
    blob: () => Promise.resolve(new Blob([drawing.svg], { type: "image/svg+xml" })),
    write: () => navigator.clipboard.writeText(drawing.svg),
  });

export const copyPicture = (drawing: Drawing): Promise<void> =>
  copy({
    done: "Picture copied",
    file: "diagram.png",
    blob: () => toPng(drawing),
    write: (blob) => navigator.clipboard.write([new ClipboardItem({ "image/png": blob })]),
  });
