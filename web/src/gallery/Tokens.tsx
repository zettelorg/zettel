import { cx } from "../ui";
import { Specimen, Stack } from "./parts";

const surfaces: readonly (readonly [string, string])[] = [
  ["canvas", "bg-canvas"],
  ["sidebar", "bg-sidebar"],
  ["surface", "bg-surface"],
  ["sunken", "bg-sunken"],
  ["hover", "bg-hover"],
  ["pressed", "bg-pressed"],
  ["selected", "bg-selected"],
  ["accent", "bg-accent"],
  ["accent-soft", "bg-accent-soft"],
  ["danger", "bg-danger"],
  ["danger-soft", "bg-danger-soft"],
  ["ok-soft", "bg-ok-soft"],
  ["warn-soft", "bg-warn-soft"],
  ["mark", "bg-mark"],
  ["comment", "bg-comment"],
  ["cursor-1", "bg-cursor-1"],
  ["cursor-2", "bg-cursor-2"],
  ["line", "bg-line"],
  ["line-strong", "bg-line-strong"],
  ["line-control", "bg-line-control"],
];

const inks: readonly (readonly [string, string])[] = [
  ["ink", "text-ink"],
  ["ink-muted", "text-ink-muted"],
  ["ink-faint", "text-ink-faint"],
  ["accent-text", "text-accent-text"],
  ["danger", "text-danger"],
  ["ok", "text-ok"],
  ["warn", "text-warn"],
];

const scale: readonly (readonly [string, string])[] = [
  ["title", "text-title leading-tight font-bold tracking-title"],
  ["h1", "text-h1 leading-tight font-bold tracking-title"],
  ["h2", "text-h2 leading-tight font-[650] tracking-title"],
  ["h3", "text-h3 font-[650]"],
  ["body", "text-body leading-body"],
  ["lg", "text-lg"],
  ["base", "text-base"],
  ["sm", "text-sm"],
  ["xs", "text-xs"],
  ["2xs", "text-2xs"],
  ["code", "font-mono text-code"],
];

export function Tokens() {
  return (
    <Stack>
      <Specimen
        title="Fills and lines"
        className="grid grid-cols-2 gap-3 shell:grid-cols-4 wide:grid-cols-5"
      >
        {surfaces.map(([name, fill]) => (
          <div key={name} className="text-xs text-ink-muted">
            <div className={cx("mb-1.5 h-12 rounded-md shadow-sm", fill)} />
            {name}
          </div>
        ))}
      </Specimen>
      <Specimen title="Ink" className="gap-x-6">
        {inks.map(([name, ink]) => (
          <span key={name} className={cx("text-base font-medium", ink)}>
            {name}
          </span>
        ))}
      </Specimen>
      <Specimen
        title="Type"
        note="Figtree for text, JetBrains Mono for code."
        className="grid gap-3"
      >
        {scale.map(([name, type]) => (
          <div key={name} className="flex min-w-0 items-baseline gap-4">
            <span className="w-10 shrink-0 text-2xs text-ink-faint">{name}</span>
            <span className={cx("min-w-0 truncate", type)}>Save acknowledgements 0123</span>
          </div>
        ))}
      </Specimen>
      <Specimen title="Radius and shadow" className="gap-5">
        <div className="grid size-20 place-items-center rounded-xs bg-surface text-xs shadow-sm">
          xs, sm
        </div>
        <div className="grid size-20 place-items-center rounded-sm bg-surface text-xs shadow-sm">
          sm, sm
        </div>
        <div className="grid size-20 place-items-center rounded-md bg-surface text-xs shadow-md">
          md, md
        </div>
        <div className="grid size-20 place-items-center rounded-lg bg-surface text-xs shadow-lg">
          lg, lg
        </div>
      </Specimen>
    </Stack>
  );
}
