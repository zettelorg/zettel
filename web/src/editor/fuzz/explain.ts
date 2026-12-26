import { bodyOf } from "../collab/body";
import type { Step, Trace } from "./trace";
import { type Failure, type MakeNetwork, runTrace, World } from "./world";

function describeStep(step: Step): string {
  if (step.type !== "operation") return JSON.stringify(step);
  const { name, line, offset, extra } = step.operation;
  const numbers = [line, offset, extra].map((value) => value.toFixed(2)).join(" ");
  return `client ${step.client} ${name} ${numbers}`;
}

/** Replays a trace and lists each document whenever it changes. */
export function describeWorld(makeNetwork: MakeNetwork, trace: Trace): string[] {
  const world = new World(makeNetwork, trace);
  const shown: string[] = [];
  const lines: string[] = [];
  const show = (label: string) => {
    lines.push(label);
    for (const { doc, index } of world.clients) {
      const page = bodyOf(doc).toJSON();
      if (shown[index] !== page) lines.push(`  ${index}: ${page}`);
      shown[index] = page;
    }
  };
  show("start");
  try {
    for (const step of trace.steps) {
      world.run(step);
      show(describeStep(step));
    }
    world.settle(trace.seed);
  } catch (error) {
    lines.push(`threw ${String(error)}`);
  }
  show("settled");
  for (const { class: kind, cause, detail } of world.failures) {
    lines.push(`${kind}: ${cause}: ${detail}`);
  }
  world.destroy();
  return lines;
}

/** Drops steps and blocks while the same failure with the same cause remains. */
export function shrink(makeNetwork: MakeNetwork, trace: Trace, failure: Failure): Trace {
  let best = trace;
  const keepIfItFails = (candidate: Trace) => {
    const fails = runTrace(makeNetwork, candidate).some(
      (found) => found.class === failure.class && found.cause === failure.cause,
    );
    if (fails) best = candidate;
  };
  for (let chunk = Math.ceil(best.steps.length / 2); chunk >= 1; chunk = Math.floor(chunk / 2)) {
    for (let start = best.steps.length - chunk; start >= 0; start -= chunk) {
      keepIfItFails({ ...best, steps: best.steps.toSpliced(start, chunk) });
    }
  }
  for (let index = best.blocks.length - 1; index > 0; index--) {
    keepIfItFails({ ...best, blocks: best.blocks.toSpliced(index, 1) });
  }
  return best;
}
