import { full, paints, pathOf, type Shape } from "./drawing";

export type AppIconSize = "md" | "lg";

const sizes: Record<AppIconSize, string> = {
  /** Beside the name of the app. */
  md: "size-7",
  /** By itself, over a heading. */
  lg: "size-10",
};

/** The colour of the theme that a part is painted with. */
function paintOf({ part }: Shape) {
  const { token, strength } = paints[part];
  return { colour: `var(--${token})`, strength };
}

function Drawn({ shape }: { shape: Shape }) {
  const { colour, strength } = paintOf(shape);
  switch (shape.kind) {
    case "box":
      return (
        <rect
          x={shape.x}
          y={shape.y}
          width={shape.side}
          height={shape.side}
          rx={shape.corner}
          fill={colour}
          fillOpacity={strength}
        />
      );
    case "disc":
      return (
        <circle cx={shape.cx} cy={shape.cy} r={shape.r} fill={colour} fillOpacity={strength} />
      );
    case "line":
      return (
        <path
          d={pathOf(shape)}
          fill="none"
          stroke={colour}
          strokeOpacity={strength}
          strokeWidth={shape.width}
          strokeLinejoin="round"
        />
      );
  }
}

export interface AppIconProps {
  size?: AppIconSize;
  /** Names the icon for screen readers. Leave it out where the name of the app stands beside it. */
  label?: string;
  className?: string;
}

/**
 * Zettel's icon, drawn from the same shapes as the files a browser shows in its tab, in the
 * colours of the theme. Where somebody has asked their system for its own few colours, it is drawn
 * in two of those: the tokens are given other values for this one picture.
 */
export function AppIcon({ size = "md", label, className = "" }: AppIconProps) {
  const naming =
    label === undefined ? { "aria-hidden": true } : { role: "img", "aria-label": label };
  return (
    <svg
      {...naming}
      viewBox={`0 0 ${full.side} ${full.side}`}
      className={`shrink-0 forced-colors:[--accent:CanvasText] forced-colors:[--on-accent:Canvas] ${sizes[size]} ${className}`}
    >
      {full.shapes.map((shape, at) => (
        // The shapes never change places.
        <Drawn key={at} shape={shape} />
      ))}
    </svg>
  );
}
