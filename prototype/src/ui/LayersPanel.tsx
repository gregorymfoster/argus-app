// Deep mode's Layers panel (Greg, 2026-12-30: "build everything you think is useful
// photoshop wise, but all in a deep mode"). The Recipe's `local` list read as a Photoshop
// layer stack: top of the list is the last thing applied. Each Layer keeps its selection
// as a prompt, not pixels, so the stack still re-resolves on every Photo of a Shoot.
import {
  MousePointerClick,
  Sun,
  ChevronDown,
  Eye,
  EyeOff,
  Folder,
  Layers2 as LayersIcon,
  SlidersHorizontal,
  Bandage,
  Users,
} from "lucide-react";
import type { LocalAdjust, Recipe } from "../domain/types";
import { BLENDS } from "../domain/layers";
import { useRef, useState } from "react";
import { recipeOf, useLibrary } from "../store/library";
import {
  checkWords,
  matchLayer,
  peopleOf,
  type Matched,
} from "../data/liveEdit";
import { errorText } from "../data/errors";
import { ProgressBar } from "./Progress";
import { Button } from "@/components/ui/button";
import { useHotkeys } from "./hotkeys";
import { MASK_COLORS } from "./PhotoView";
import { AI_KINDS, kindIcon } from "./MaskingPanel";
import { PHOTO_BY_ID } from "../data/shoot";
import { toast } from "sonner";
import { Kbd } from "./kit";
import { useDeepModels } from "../data/models";
import { openSettings } from "../settings/Settings";

type Props = {
  photoId: string;
  recipe: Recipe;
  sel: string | null;
  onSel: (id: string | null) => void;
  /** Open the Base edit (global sliders) or Retouch (Spots) in the right-hand panel. */
  onOpen: (tab: "edit" | "heal") => void;
  /** Start painting into the selected brush Layer. */
  onBrush: () => void;
  /** The rest of the Shoot, for Match layer. */
  others: string[];
  /** The Select tool (W): click or box what to select on the photo. */
  selecting: boolean;
  onSelecting: (on: boolean) => void;
};

/** Rows top to bottom: the last Layer applied first, a group's Layers under one header. */
function rows(local: LocalAdjust[]) {
  const out: (
    | { kind: "layer"; l: LocalAdjust; i: number }
    | { kind: "group"; name: string; members: LocalAdjust[] }
  )[] = [];
  for (let i = local.length - 1; i >= 0; i--) {
    const l = local[i];
    const last = out[out.length - 1];
    if (
      l.group &&
      !(last && last.kind === "layer" && last.l.group === l.group) &&
      !(last && last.kind === "group" && last.name === l.group)
    ) {
      out.push({
        kind: "group",
        name: l.group,
        members: local.filter((x) => x.group === l.group),
      });
    }
    out.push({ kind: "layer", l, i });
  }
  return out;
}

export function LayersPanel({
  photoId,
  recipe,
  sel,
  onSel,
  onOpen,
  onBrush,
  others,
  selecting,
  onSelecting,
}: Props) {
  const { state, dispatch } = useLibrary();
  const local = recipe.local;
  const set = (next: LocalAdjust[], label: string) =>
    dispatch({
      type: "recipe/set",
      id: photoId,
      recipe: { ...recipe, local: next },
      label,
      by: "you",
    });
  const patch = (ids: string[], change: Partial<LocalAdjust>, label: string) =>
    set(
      local.map((l) => (ids.includes(l.id) ? { ...l, ...change } : l)),
      label,
    );
  const at = local.findIndex((l) => l.id === sel);
  const cur = at >= 0 ? local[at] : null;

  // Photoshop's keys: ⌘] / ⌘[ move a Layer up or down, ⌘J duplicates, ⌘G groups, ⇧⌘G ungroups.
  const move = (by: number) => {
    const to = at + by;
    if (!cur || to < 0 || to >= local.length) return;
    const next = [...local];
    [next[at], next[to]] = [next[to], next[at]];
    set(next, `Moved ${cur.name} ${by > 0 ? "up" : "down"}`);
  };
  const duplicate = () => {
    if (!cur) return;
    const copy = {
      ...cur,
      id: `${cur.id}-copy${Date.now()}`,
      name: `${cur.name} copy`,
      source: "you" as const,
    };
    set(
      [...local.slice(0, at + 1), copy, ...local.slice(at + 1)],
      `Duplicated ${cur.name}`,
    );
    onSel(copy.id);
  };
  const group = () => {
    if (!cur) return;
    const taken = new Set(local.map((l) => l.group).filter(Boolean));
    let n = 1;
    while (taken.has(`Group ${n}`)) n++;
    patch([cur.id], { group: `Group ${n}` }, `Grouped ${cur.name}`);
  };
  useHotkeys("mod+bracketright", (e) => (e.preventDefault(), move(1)), [
    sel,
    recipe,
  ]);
  useHotkeys("mod+bracketleft", (e) => (e.preventDefault(), move(-1)), [
    sel,
    recipe,
  ]);
  useHotkeys("mod+j", (e) => (e.preventDefault(), duplicate()), [sel, recipe]);
  useHotkeys("mod+g", (e) => (e.preventDefault(), group()), [sel, recipe]);
  useHotkeys(
    "mod+shift+g",
    (e) => (
      e.preventDefault(),
      cur?.group &&
        patch([cur.id], { group: undefined }, `Ungrouped ${cur.name}`)
    ),
    [sel, recipe],
  );
  useHotkeys(
    "alt+bracketright",
    () => at >= 0 && at < local.length - 1 && onSel(local[at + 1].id),
    [sel, recipe],
  );
  useHotkeys("alt+bracketleft", () => at > 0 && onSel(local[at - 1].id), [
    sel,
    recipe,
  ]);

  // Dodge and burn, the retoucher's way: two painted Layers in one group, lighter and darker,
  // Soft Light so they shape light without shifting colour. Paint with B; strokes add to the
  // selected Layer.
  const dodgeBurn = () => {
    const t = Date.now();
    const layer = (name: string, exposure: number): LocalAdjust => ({
      id: `${name.toLowerCase()}${t}`,
      name,
      mask: { kind: "brush", dots: [] },
      adjust: { exposure },
      blend: "softLight",
      group: "Dodge & Burn",
      source: "you",
    });
    const burn = layer("Burn", -0.6);
    const dodge = layer("Dodge", 0.6);
    set([...local, burn, dodge], "Added Dodge & Burn");
    onSel(dodge.id);
    onBrush();
  };

  // A Layer per person, each cut from whoever stands beside them, in one "People" group:
  // dim a background person, warm the couple, leave the rest.
  const [finding, setFinding] = useState(false);
  const eachPerson = async () => {
    const p = PHOTO_BY_ID[photoId];
    if (!p) return;
    setFinding(true);
    try {
      const people = await peopleOf(p);
      if (!people.length) return void toast("Found no people in this photo.");
      const t = Date.now();
      const made = people.map((_, i): LocalAdjust => ({
        id: `person${i + 1}-${t}`,
        name: `Person ${i + 1}`,
        mask: { kind: "person", person: i, parts: ["whole"] },
        adjust: {},
        group: "People",
        source: "you",
      }));
      set(
        [...local, ...made],
        `Added ${made.length === 1 ? "a Layer" : `${made.length} Layers`} for people`,
      );
      onSel(made[0].id);
    } catch (e) {
      toast(`Couldn't find people: ${errorText(e)}`);
    } finally {
      setFinding(false);
    }
  };
  // Match layer: carry the selected Layer to the rest of the Shoot, fitted per Photo so it
  // lands the same (engine `match_layer`). One Photo at a time, so the bar knows how far it is;
  // the whole match is one Undo.
  // Select by words: a Layer only for words the engine can find, else its sentence says which it knows.
  const [words, setWords] = useState("");
  const now = useRef({ photoId, local, set });
  now.current = { photoId, local, set };
  const selectWords = async () => {
    const text = words.trim();
    if (!text) return;
    try {
      await checkWords(photoId, text);
    } catch (e) {
      return dispatch({ type: "toast", text: errorText(e) });
    }
    if (now.current.photoId !== photoId) return;
    const layer: LocalAdjust = {
      id: `words${Date.now()}`,
      name: text[0].toUpperCase() + text.slice(1),
      mask: { kind: "words", text },
      adjust: {},
      source: "you",
    };
    now.current.set([...now.current.local, layer], `Selected ${text}`);
    onSel(layer.id);
    setWords("");
  };
  const deep = useDeepModels();
  const [run, setRun] = useState<{
    name: string;
    done: number;
    total: number;
    started: number;
  } | null>(null);
  const stop = useRef(false);
  const matchAll = async () => {
    if (!cur || run || !others.length) return;
    const layer = cur;
    stop.current = false;
    const started = performance.now();
    setRun({ name: layer.name, done: 0, total: others.length, started });
    const got: [string, Matched][] = [];
    let failed = 0;
    for (const id of others) {
      if (stop.current) break;
      try {
        got.push([
          id,
          await matchLayer(photoId, recipe, layer.id, id, recipeOf(state, id)),
        ]);
      } catch (e) {
        console.error("match_layer failed", id, e);
        failed++;
      }
      setRun({
        name: layer.name,
        done: got.length + failed,
        total: others.length,
        started,
      });
    }
    setRun(null);
    if (!got.length)
      return dispatch({
        type: "toast",
        text: stop.current
          ? "Match stopped. Nothing changed."
          : `Could not match ${layer.name}.`,
      });
    dispatch({
      type: "batch",
      label: `Matched ${layer.name} on ${got.length} Photos`,
      actions: got.map(([id, m]) => ({
        type: "recipe/set",
        id,
        recipe: m.recipe,
        label: `Matched ${layer.name}`,
        by: "you",
      })),
    });
    const missed = got.filter(([, m]) => m.missed).length;
    const unlike = got.filter(([, m]) => m.unlike).length;
    const notes = [
      missed && `its Mask found nothing on ${missed}`,
      unlike && `${unlike} too unlike to match fully`,
      failed && `${failed} failed`,
      stop.current && "stopped early",
    ].filter(Boolean);
    dispatch({
      type: "toast",
      text: `Matched ${layer.name} on ${got.length} Photos${notes.length ? `; ${notes.join(", ")}` : ""}.`,
    });
  };
  const left =
    run && run.done
      ? ((performance.now() - run.started) / 1000 / run.done) *
        (run.total - run.done)
      : null;
  const spots = (recipe.spots ?? []).length;
  return (
    <aside
      className="panel layers-panel"
      aria-label="Layers"
      data-testid="layers-panel"
    >
      <div className="panel-head">
        <LayersIcon size={13} />
        <span>Layers</span>
        <span className="grow" />
        <span className="dev-note mono">{local.length}</span>
      </div>
      <div className="layers-select">
        <button
          className={`layer-tool ${selecting ? "on" : ""}`}
          aria-pressed={selecting}
          onClick={() => onSelecting(!selecting)}
          title="Click a thing to select it, Alt-click to leave a part out, drag a box around it"
          data-testid="layer-select-tool"
        >
          <MousePointerClick size={13} />{" "}
          <span className="grow">Select object</span> <Kbd quiet>W</Kbd>
        </button>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void selectWords();
          }}
        >
          <input
            className="layer-words"
            value={words}
            onChange={(e) => setWords(e.target.value)}
            placeholder="Select by words: sky, hair, people…"
            aria-label="Select by words"
            data-testid="layer-words"
          />
        </form>
        {deep && !deep.installed && (
          <div
            className="dev-note layers-hint"
            data-testid="layers-deep-models"
          >
            Selection follows colour edges.{" "}
            <button className="link-button" onClick={() => openSettings("ai")}>
              Get sharper selection
            </button>
          </div>
        )}
      </div>
      <div className="layers-rows" role="listbox" aria-label="Layers">
        {!local.length && (
          <div className="dev-note layers-empty">
            No Layers yet. Pick what to select in the right panel.
          </div>
        )}
        {rows(local).map((r) => {
          if (r.kind === "group") {
            const off = r.members.every((m) => m.hidden);
            return (
              <div
                key={`g-${r.name}`}
                className="layer-row layer-group"
                data-testid={`layer-group-${r.name}`}
              >
                <button
                  className="layer-eye"
                  aria-label={off ? `Show ${r.name}` : `Hide ${r.name}`}
                  aria-pressed={!off}
                  onClick={() =>
                    patch(
                      r.members.map((m) => m.id),
                      { hidden: off ? undefined : true },
                      `${off ? "Showed" : "Hid"} ${r.name}`,
                    )
                  }
                >
                  {off ? <EyeOff size={12} /> : <Eye size={12} />}
                </button>
                <ChevronDown size={12} className="faint" />
                <Folder size={12} className="faint" />
                <span className="grow trunc">{r.name}</span>
              </div>
            );
          }
          const { l, i } = r;
          const Icon = kindIcon(l.mask);
          const blend = BLENDS.find((b) => b.value === (l.blend ?? "normal"))!;
          return (
            <div
              key={l.id}
              role="option"
              aria-selected={sel === l.id}
              className={`layer-row ${l.group ? "in-group" : ""} ${sel === l.id ? "sel" : ""} ${l.hidden ? "off" : ""}`}
              onClick={() => onSel(l.id)}
              data-testid={`layer-${i}`}
            >
              <button
                className="layer-eye"
                aria-label={l.hidden ? `Show ${l.name}` : `Hide ${l.name}`}
                aria-pressed={!l.hidden}
                onClick={(e) => {
                  e.stopPropagation();
                  patch(
                    [l.id],
                    { hidden: l.hidden ? undefined : true },
                    `${l.hidden ? "Showed" : "Hid"} ${l.name}`,
                  );
                }}
              >
                {l.hidden ? <EyeOff size={12} /> : <Eye size={12} />}
              </button>
              <Icon
                size={13}
                style={{ color: MASK_COLORS[i % MASK_COLORS.length] }}
              />
              <span className="grow trunc">{l.name}</span>
              {blend.short && (
                <span className="dev-note" title={blend.label}>
                  {blend.short}
                </span>
              )}
              {l.opacity !== undefined && l.opacity < 100 && (
                <span className="dev-note mono">{Math.round(l.opacity)}%</span>
              )}
              {(l.source === "ai" || AI_KINDS.includes(l.mask.kind)) && (
                <span className="dev-note mono">AI</span>
              )}
            </div>
          );
        })}
        <button
          className="layer-row layer-add"
          onClick={dodgeBurn}
          disabled={local.some((l) => l.group === "Dodge & Burn")}
          data-testid="layer-dodge-burn"
        >
          <span className="layer-eye" />
          <Sun size={13} className="faint" />
          <span className="grow trunc">Add Dodge &amp; Burn</span>
        </button>
        <button
          className="layer-row layer-add"
          onClick={eachPerson}
          disabled={finding || local.some((l) => l.group === "People")}
          data-testid="layer-each-person"
        >
          <span className="layer-eye" />
          <Users size={13} className="faint" />
          <span className="grow trunc">
            {finding ? "Finding people…" : "A Layer per person"}
          </span>
        </button>
        <div className="layer-sep" />
        <button
          className="layer-row"
          onClick={() => onOpen("heal")}
          data-testid="layer-retouch"
        >
          <span className="layer-eye" />
          <Bandage size={13} className="faint" />
          <span className="grow trunc">Retouch</span>
          <span className="dev-note mono">{spots ? `${spots} spots` : ""}</span>
        </button>
        <button
          className="layer-row"
          onClick={() => onOpen("edit")}
          data-testid="layer-base"
        >
          <span className="layer-eye" />
          <SlidersHorizontal size={13} className="faint" />
          <span className="grow trunc">Base edit</span>
        </button>
      </div>
      {cur && (
        <div className="layers-match">
          {run ? (
            <ProgressBar
              label={`Matching ${run.name}`}
              done={run.done}
              total={run.total}
              eta={left}
              testId="match-progress"
              onCancel={() => (stop.current = true)}
            />
          ) : (
            <Button
              variant="outline"
              size="sm"
              disabled={!others.length}
              onClick={() => void matchAll()}
              title="Copy this Layer to the rest of the Shoot, fitted so it lands the same on each Photo"
              data-testid="layer-match"
            >
              Match {cur.name} on {others.length} Photos
            </Button>
          )}
        </div>
      )}
      <div className="layers-keys dev-note">
        <span>
          <Kbd quiet>⌘]</Kbd> <Kbd quiet>⌘[</Kbd> move
        </span>
        <span>
          <Kbd quiet>⌘J</Kbd> copy
        </span>
        <span>
          <Kbd quiet>⌘G</Kbd> group
        </span>
        <span>
          <Kbd quiet>Esc</Kbd> leave
        </span>
      </div>
    </aside>
  );
}
