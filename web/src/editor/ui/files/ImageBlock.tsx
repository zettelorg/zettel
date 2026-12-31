import { Image as ImageIcon, ImageOff } from "lucide-react";
import { type ReactNode, useLayoutEffect, useRef, useState } from "react";

import type { FileId } from "@/api/types";
import { Icon } from "@/ui";

import { AlignBar } from "./AlignBar";
import { useCanEdit } from "../useCanEdit";
import type { PageFiles } from "./context";
import { backToText, leaveOnEscape } from "./controls";
import { fileIdOf } from "./kinds";
import { rememberShape, usePictureLoad } from "./loading";
import {
  AGAIN_SOON,
  Empty,
  Failed,
  type FilePartProps,
  Missing,
  pageOf,
  Unsure,
  Uploading,
  useUpload,
  Waiting,
} from "./pieces";
import type { Upload } from "./record";
import { storedShape, WIDTH } from "./shape";
import { COPYING, UNCHECKED, UNCOPIED } from "./standing";
import { useWidth } from "./width";

const altOf = (part: FilePartProps): string => {
  const alt: unknown = part.node.attrs["alt"];
  return typeof alt === "string" ? alt : "";
};

/** What a screen reader says for a picture that nobody has described yet. */
const UNDESCRIBED = "Image without a description";

/**
 * The words for a picture, for those who cannot see it. Written when the field is left, as a step
 * of undo of its own, and also when the field goes without being left: with its page, or with the
 * window.
 */
function Description({ part }: { part: FilePartProps }) {
  const alt = altOf(part);
  const [draft, setDraft] = useState<string | null>(null);
  // Enter and Escape decide, and then leave the field: its blur has nothing left to do.
  const isDecided = useRef(false);
  const keep = () => {
    if (draft !== null && draft !== alt)
      part.setAttribute("description", "alt", draft === "" ? null : draft);
    setDraft(null);
  };
  const latest = useRef(keep);
  useLayoutEffect(() => {
    latest.current = keep;
  });
  // Before the editor goes with the page, which is why this cannot wait for an effect.
  useLayoutEffect(() => {
    const go = () => latest.current();
    window.addEventListener("pagehide", go);
    return () => {
      window.removeEventListener("pagehide", go);
      go();
    };
  }, []);
  const decide = (kept: boolean) => {
    isDecided.current = true;
    if (kept) keep();
    else setDraft(null);
    backToText(part);
  };
  return (
    <input
      className="blk-describe"
      aria-label="Description"
      placeholder="Describe the picture for those who cannot see it"
      value={draft ?? alt}
      onChange={(event) => setDraft(event.target.value)}
      onFocus={() => {
        isDecided.current = false;
      }}
      onBlur={() => {
        if (!isDecided.current) keep();
      }}
      onKeyDown={(event) => {
        // Enter that ends a word of an input method is not the end of the description.
        if (event.nativeEvent.isComposing) return;
        if (event.key !== "Enter" && event.key !== "Escape") return;
        event.preventDefault();
        decide(event.key === "Enter");
      }}
    />
  );
}

interface PictureProps {
  part: FilePartProps;
  src: string;
  /** What the size of the picture is remembered by: its file, or its preview while it is sent. */
  known: string;
  /** Called when the picture cannot be loaded. A picture that is on its way has no such call. */
  onBroken?: () => void;
  children?: ReactNode;
}

type HandleProps = Pick<ReturnType<typeof useWidth>, "width" | "handle">;

/** The handle at the side of a picture, which changes its width. */
function WidthHandle({ part, width, handle }: { part: FilePartProps } & HandleProps) {
  return (
    <div
      role="slider"
      tabIndex={0}
      aria-label="Width"
      aria-orientation="horizontal"
      aria-valuemin={WIDTH.min}
      aria-valuemax={WIDTH.max}
      aria-valuenow={width}
      aria-valuetext={`${width} percent`}
      className="blk-resize"
      {...handle}
      onKeyDown={(event) => {
        leaveOnEscape(part)(event);
        handle.onKeyDown(event);
      }}
    />
  );
}

/**
 * The picture at its width. Whoever may change the page gets the handle that changes it. It is
 * loaded when it comes near what is seen, and its room is kept until then: as large as its block
 * says it is, or as it was when it was last seen, or in the shape of a photograph for one that
 * nobody has seen yet.
 */
function Picture({ part, src, known, onBroken, children }: PictureProps) {
  const room = useRef<HTMLDivElement>(null);
  const { width, isSized, handle } = useWidth(part, room);
  const mayEdit = useCanEdit(part.editor);
  const shapes = pageOf(part)?.record.shapes;
  const [isLoaded, setLoaded] = useState(false);
  const shape = storedShape(part.node) ?? shapes?.get(known);
  return (
    <div ref={room} className="blk-figure-room">
      <figure
        className="blk-figure"
        data-sized={isSized || undefined}
        data-unshaped={(!isLoaded && !shape) || undefined}
        style={isSized ? { inlineSize: `${width}%` } : undefined}
      >
        <img
          className="blk-picture"
          // A browser that reads the address first loads the picture at once. React writes the
          // address of a picture last, wherever it stands here.
          loading="lazy"
          decoding="async"
          src={src}
          width={shape?.width}
          height={shape?.height}
          alt={altOf(part) || UNDESCRIBED}
          draggable={false}
          onLoad={(event) => {
            if (shapes) rememberShape(shapes, known, event.currentTarget);
            setLoaded(true);
          }}
          onError={onBroken}
        />
        {mayEdit && <WidthHandle part={part} width={width} handle={handle} />}
        {mayEdit && <AlignBar part={part} />}
        {children}
      </figure>
    </div>
  );
}

const glyph = <Icon icon={ImageIcon} size="lg" />;
const gone = <Icon icon={ImageOff} />;

function Sending({ part, upload }: { part: FilePartProps; upload: Upload }) {
  if (upload.is === "failed") return <Failed part={part} upload={upload} />;
  const status = <Uploading part={part} upload={upload} />;
  if (upload.preview === null) return status;
  return (
    <Picture part={part} src={upload.preview} known={upload.preview}>
      <figcaption className="blk-figure-status">{status}</figcaption>
    </Picture>
  );
}

const UNLOADED = "This picture could not be loaded";
const CHECKING = "Checking…";

interface NamedProps {
  part: FilePartProps;
  page: PageFiles;
  file: FileId;
}

/**
 * A block that names a picture. It is shown from its address. Only when that fails is the page
 * asked whether it has the file, and a page that cannot be asked has not said no: the picture is
 * loaded again by itself a few times before anybody has to ask for it.
 */
function Named({ part, page, file }: NamedProps) {
  const { shown, isBroken, isWaiting, broke, again } = usePictureLoad(page, file);
  const mayEdit = useCanEdit(part.editor);
  const text = altOf(part) || "Image";
  if (shown === "copying") return <Waiting icon={glyph} text={text} note={COPYING} />;
  if (shown === "uncopied") {
    const copy = mayEdit ? again : null;
    return <Unsure part={part} icon={gone} text={text} note={UNCOPIED} again={copy} />;
  }
  if (!isBroken) {
    const src = page.store.url(file, "inline");
    return (
      <Picture part={part} src={src} known={file} onBroken={broke}>
        {mayEdit && <Description part={part} />}
      </Picture>
    );
  }
  if (shown === "missing") return <Missing icon={gone} text={text} />;
  if (shown === "unknown") return <Waiting icon={gone} text={text} note={CHECKING} />;
  if (isWaiting) return <Waiting icon={gone} text={text} note={AGAIN_SOON} />;
  const note = shown === "here" ? UNLOADED : UNCHECKED;
  return <Unsure part={part} icon={gone} text={text} note={note} again={again} />;
}

/** A picture: on its way, failed, named, or still to be chosen. */
export function ImageBlock(part: FilePartProps) {
  const upload = useUpload(part);
  const page = pageOf(part);
  const file = fileIdOf(part.node.attrs["fileId"]);
  if (upload) return <Sending part={part} upload={upload} />;
  if (page && file !== null) return <Named key={file} part={part} page={page} file={file} />;
  const alt = altOf(part);
  if (page && alt === "") {
    return (
      <Empty part={part} kind="image" icon={glyph}>
        Add an image
      </Empty>
    );
  }
  return <Missing icon={gone} text={alt === "" ? "Image" : alt} />;
}
