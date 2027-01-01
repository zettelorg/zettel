import { ArrowDown, ArrowUp, Plus, Trash2 } from "lucide-react";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";

import { errorMessage } from "@/api/errors";
import { keys } from "@/api/keys";
import { limits } from "@/api/limits";
import { request, type RequestInput } from "@/api/request";
import { fitted, onOneLine } from "@/api/single-line";
import type {
  AccessLevel,
  BlockColor,
  Database,
  OptionId,
  Property,
  PropertyOption,
} from "@/api/types";
import { useWorkspace } from "@/app/session";
import { atLeastLevel } from "@/features/sharing";
import {
  Button,
  cx,
  Dialog,
  FormError,
  Icon,
  IconButton,
  Menu,
  MenuItem,
  tagColors,
  tagFills,
} from "@/ui";

import { useShown } from "../context";

type OptionChange = NonNullable<RequestInput<`PATCH ${typeof O}/{option_id}`>["body"]>;

const O = "/api/workspaces/{workspace_id}/properties/{property_id}/options";

const colourNames: Record<BlockColor, string> = {
  grey: "Grey",
  blue: "Blue",
  green: "Green",
  amber: "Amber",
  rose: "Rose",
  violet: "Violet",
};

/** The name of an option, stored when the field is left. */
function NameField({
  name,
  label,
  onSave,
}: {
  name: string;
  label: string;
  /** With the name that it had when somebody began to write another one. */
  onSave: (name: string, seen: string) => void;
}) {
  const [typed, setTyped] = useState<string | null>(null);
  const [seen, setSeen] = useState<string | null>(null);
  const save = () => {
    const wanted = onOneLine(typed ?? name).trim();
    if (wanted !== "" && wanted !== name) onSave(wanted, seen ?? name);
    setTyped(null);
    setSeen(null);
  };
  return (
    <input
      type="text"
      aria-label={label}
      dir="auto"
      value={typed ?? name}
      onChange={(event) => {
        setTyped(fitted(event.target.value, limits.property_name_chars).text);
        setSeen(seen ?? name);
      }}
      onBlur={save}
      onKeyDown={(event) => {
        if (event.key !== "Enter" || event.nativeEvent.isComposing) return;
        event.preventDefault();
        save();
      }}
      className="h-control min-w-0 flex-1 rounded-sm border border-transparent bg-transparent px-2 text-sm outline-offset-0 hover:bg-hover pointer-coarse:text-body"
    />
  );
}

export interface OptionsDialogProps {
  property: Property;
  level: AccessLevel;
  onClose: () => void;
}

/** The options of a select: what they are called, their colours and their order, which is that of the groups. */
export function OptionsDialog({ property, level, onClose }: OptionsDialogProps) {
  const { id: workspace_id } = useWorkspace();
  const { setup } = useShown();
  const [error, setError] = useState<unknown>(null);
  const [typed, setTyped] = useState("");
  const options = property.options ?? [];
  const mayDelete = atLeastLevel(level, "full");
  const { data: asked } = useQuery({
    queryKey: [...keys.properties(workspace_id), "one", property.id],
    queryFn: ({ signal }) =>
      request(
        "GET /api/workspaces/{workspace_id}/properties/{property_id}",
        { path: { workspace_id, property_id: property.id } },
        signal,
      ),
    enabled: mayDelete,
  });
  const gone = asked?.deleted_options ?? [];
  const path = { workspace_id, property_id: property.id };
  const run = (send: (now: Database) => Promise<unknown>, onFailed?: () => void) => {
    setError(null);
    void setup.run({ notDone: "", send, isSaid: true }).catch((failure: unknown) => {
      setError(failure);
      onFailed?.();
    });
  };
  const send = (option_id: OptionId, body: OptionChange) =>
    request(`PATCH ${O}/{option_id}`, { path: { ...path, option_id }, body });
  const change = ({ id }: PropertyOption, body: OptionChange) => run(() => send(id, body));
  const optionsIn = ({ columns }: Database) =>
    columns.find((column) => column.id === property.id)?.options ?? [];
  /** Whether it is there by then: the press before has done the same thing already. */
  const has = (now: Database, id: OptionId) => optionsIn(now).some((option) => option.id === id);
  /** One place from where it is by then: another press can have moved it already. */
  const move = ({ id }: PropertyOption, by: 1 | -1) =>
    run(async (now) => {
      const all = optionsIn(now);
      const at = all.findIndex((option) => option.id === id);
      const after = all[by === 1 ? at + 1 : at - 2];
      if (at < 0 || (by === 1 ? after === undefined : at === 0)) return;
      await send(id, after === undefined ? { position: "first" } : { after_option_id: after.id });
    });
  const add = () => {
    const name = onOneLine(typed).trim();
    if (name === "") return;
    // Another press makes no second one.
    setTyped("");
    run(
      () => request(`POST ${O}`, { path, body: { name } }),
      () => setTyped((now) => now || name),
    );
  };
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      size="sm"
      title={`Options of “${property.name}”`}
    >
      <ul className="grid gap-1">
        {options.map((option, at) => (
          <li key={option.id} className="flex items-center gap-1">
            <Menu
              trigger={
                <button
                  type="button"
                  aria-label={`Colour of ${option.name}: ${colourNames[option.color]}`}
                  className="grid size-control shrink-0 place-items-center rounded-sm hover:bg-hover"
                >
                  <span
                    className={cx(
                      "size-4 rounded-full border border-line-strong",
                      tagFills[option.color],
                    )}
                  />
                </button>
              }
            >
              {tagColors.map((color) => (
                <MenuItem
                  key={color}
                  onClick={() => change(option, { color, expected_color: option.color })}
                >
                  <span className="flex items-center gap-2">
                    <span
                      className={cx(
                        "size-4 rounded-full border border-line-strong",
                        tagFills[color],
                      )}
                    />
                    {colourNames[color]}
                  </span>
                </MenuItem>
              ))}
            </Menu>
            <NameField
              name={option.name}
              label={`Name of the option ${option.name}`}
              onSave={(name, seen) => change(option, { name, expected_name: seen })}
            />
            <IconButton
              icon={ArrowUp}
              size="sm"
              label={`Move ${option.name} up`}
              disabled={at === 0}
              onClick={() => move(option, -1)}
            />
            <IconButton
              icon={ArrowDown}
              size="sm"
              label={`Move ${option.name} down`}
              disabled={at === options.length - 1}
              onClick={() => move(option, 1)}
            />
            {mayDelete && (
              <IconButton
                icon={Trash2}
                size="sm"
                label={`Delete ${option.name}`}
                onClick={() =>
                  run(async (now) => {
                    if (!has(now, option.id)) return;
                    const at = { ...path, option_id: option.id };
                    await request(`DELETE ${O}/{option_id}`, { path: at });
                  })
                }
              />
            )}
          </li>
        ))}
      </ul>
      <div className="mt-2 flex gap-2">
        <input
          type="text"
          aria-label="Name of a new option"
          placeholder="New option"
          dir="auto"
          value={typed}
          onChange={(event) =>
            setTyped(fitted(event.target.value, limits.property_name_chars).text)
          }
          onKeyDown={(event) => {
            if (event.key !== "Enter" || event.nativeEvent.isComposing) return;
            event.preventDefault();
            add();
          }}
          className="h-control min-w-0 flex-1 rounded-sm border border-line-control bg-canvas px-2 text-sm outline-offset-0 pointer-coarse:text-body"
        />
        <Button iconStart={<Icon icon={Plus} />} onClick={add} disabled={typed.trim() === ""}>
          Add
        </Button>
      </div>
      {gone.length > 0 && (
        <section aria-label="Deleted options" className="mt-3">
          <h3 className="text-xs font-semibold text-ink-muted">Deleted</h3>
          <ul>
            {gone.map(({ id, name }) => (
              <li key={id} className="flex min-h-control items-center gap-2 text-sm">
                <bdi className="min-w-0 flex-1 truncate text-ink-muted">{name}</bdi>
                <Button
                  size="sm"
                  aria-label={`Bring back ${name}`}
                  onClick={() =>
                    run(async (now) => {
                      if (has(now, id)) return;
                      await request(`POST ${O}/{option_id}/restore`, {
                        path: { ...path, option_id: id },
                      });
                    })
                  }
                >
                  Bring back
                </Button>
              </li>
            ))}
          </ul>
          <p className="mt-1 text-xs text-ink-muted">
            For 30 days an option can be brought back, on every row that had it.
          </p>
        </section>
      )}
      {error !== null && <FormError className="mt-3">{errorMessage(error)}</FormError>}
    </Dialog>
  );
}
