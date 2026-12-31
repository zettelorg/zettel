import { useId, type ReactNode } from "react";

import { Part } from "./parts";

interface EitherProps<Choice extends string> {
  title: string;
  /** What there is to decide, in a sentence. */
  children: ReactNode;
  options: readonly { value: Choice; label: string; means: string }[];
  choice: Choice;
  onChoice: (choice: Choice) => void;
}

/** A decision between a few ways, each with what comes of it. */
export function Either<Choice extends string>(props: EitherProps<Choice>) {
  const { title, children, options, choice, onChoice } = props;
  const name = useId();
  return (
    <Part title={title}>
      <fieldset className="flex max-w-[36rem] flex-col gap-2.5">
        <legend className="mb-2.5 text-base text-pretty">{children}</legend>
        {options.map(({ value, label, means }) => (
          <label key={value} className="flex items-start gap-2.5 text-sm">
            <input
              type="radio"
              name={name}
              className="mt-0.5 size-4 shrink-0 accent-accent"
              checked={choice === value}
              onChange={() => onChoice(value)}
              // The label holds both lines, and would read the second as part of the name.
              aria-labelledby={`${name}-${value}-label`}
              aria-describedby={`${name}-${value}-means`}
            />
            <span className="min-w-0">
              <span id={`${name}-${value}-label`} className="block font-medium">
                {label}
              </span>
              <span
                id={`${name}-${value}-means`}
                className="block text-xs text-pretty text-ink-muted"
              >
                {means}
              </span>
            </span>
          </label>
        ))}
      </fieldset>
    </Part>
  );
}
