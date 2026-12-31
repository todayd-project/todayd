// The graph of notes (topic indexes, TI-7): every index and note of
// the journal as one picture, an edge for each line of an index. The top
// index is the middle, the indexes branch from it and the notes are the
// leaves; what no index links floats loose, as Unsorted does in the pane.
//
// Nothing here is stored: the nodes and edges are read from what the pane
// already has (`graphOf`), and where each sits is worked out again at each
// open by a force simulation (d3-force: nodes push each other apart, an edge
// pulls its two ends together). It starts from the same places each time, so
// the same journal draws the same picture.
//
// Drawn as SVG, one element a node: plenty for some hundreds of notes. The
// picture is moved and zoomed by changing the SVG's `viewBox` (the part of
// the drawing the element shows), so nothing is measured to fit it.

import { useEffect, useMemo, useRef, useState } from "react";
import { forceCollide, forceLink, forceManyBody, forceSimulation, forceX, forceY, type Simulation, type SimulationNodeDatum } from "d3-force";
import { X } from "lucide-react";
import type { Note, NotesPane } from "./api";
import { isPhone } from "./device";
import { t } from "./i18n";
import { TOP_INDEX, noteColor, trailTo } from "./NoteList";
import { LAYER } from "./layers";

export type GraphNode = {
  /** Its file's name. */
  name: string;
  title: string;
  kind: "top" | "index" | "note";
  /** A note's colour. */
  color: string | null;
  /** A note's logs waiting in New. */
  waiting: number;
  /** One of them has waited for days. */
  stale: boolean;
};

/** An index's row (`index`), or a note's link to another note (`note`, epic links: drawn muted). */
export type GraphEdge = { from: string; to: string; kind?: "index" | "note" };

export type Graph = { nodes: GraphNode[]; edges: GraphEdge[] };

/**
 * The journal as nodes and edges: each index (the top one too), each note
 * and note that isn't archived, and an edge from an index to each file a row
 * of it links. A file in two indexes has two edges; a link to an archived
 * note or to a file that is gone gives none, as it gives no row in the pane.
 */
export function graphOf(pane: NotesPane, notes: Note[]): Graph {
  const nodes: GraphNode[] = [];
  for (const i of pane.indexes) nodes.push({ name: i.name, title: i.name === TOP_INDEX ? t("Top") : i.title, kind: i.name === TOP_INDEX ? "top" : "index", color: null, waiting: 0, stale: false });
  const taken = new Set(nodes.map((n) => n.name));
  for (const t of notes) {
    if (t.status === "archived" || taken.has(t.name)) continue;
    taken.add(t.name);
    nodes.push({ name: t.name, title: t.title, kind: "note", color: t.color, waiting: t.new, stale: false });
  }
  const edges: GraphEdge[] = [];
  for (const i of pane.indexes) {
    const seen = new Set<string>();
    for (const to of i.rows) {
      if (to === i.name || seen.has(to) || !taken.has(to)) continue;
      seen.add(to);
      edges.push({ from: i.name, to });
    }
  }
  // A note's links to notes, from the link index: a muted line beside the index's (epic links, LINK-8).
  for (const l of pane.links ?? []) {
    if (l.from === l.to || !taken.has(l.from) || !taken.has(l.to) || edges.some((e) => e.kind === "note" && e.from === l.from && e.to === l.to)) continue;
    edges.push({ from: l.from, to: l.to, kind: "note" });
  }
  return { nodes, edges };
}

// The way down to an index is the pane's own reckoning, used here for a click on an index.
export { trailTo };

type Placed = SimulationNodeDatum & { name: string; r: number; hub: boolean };
type Layout = { sim: Simulation<Placed, undefined>; at: Map<string, Placed> };
type View = { x: number; y: number; w: number; h: number };

const RADIUS = { top: 9, index: 6.5, note: 4.5 };

/** An edge's length at rest: between two indexes, and from an index to a note. */
const HUB_APART = 95;
const LEAF_APART = 26;

/** Labels of notes show at any zoom in a graph this small; past it, from `LABEL_ZOOM` or when pointed at. */
const FEW = 40;
const LABEL_ZOOM = 1.5;

/**
 * Where each node sits once the forces are at rest. `before` keeps the
 * nodes already drawn where they were, so a note filed while the graph is
 * open moves a little and the rest stays.
 */
function settle(graph: Graph, before?: Map<string, Placed>): Layout {
  const placed: Placed[] = graph.nodes.map((n) => {
    const was = before?.get(n.name);
    return { name: n.name, hub: n.kind === "top" || n.kind === "index", r: RADIUS[n.kind], ...(was ? { x: was.x, y: was.y } : {}) };
  });
  const hub = new Set(placed.filter((p) => p.hub).map((p) => p.name));
  // d3 swaps an edge's two names for the nodes themselves once it starts.
  const isHub = (end: string | Placed) => hub.has(typeof end === "string" ? end : end.name);
  const sim = forceSimulation(placed)
    .force("link", forceLink<Placed, { source: string | Placed; target: string | Placed }>(graph.edges.map((e) => ({ source: e.from, target: e.to }))).id((n) => n.name).distance((l) => (isHub(l.source) && isHub(l.target) ? HUB_APART : LEAF_APART)))
    // An index pushes harder than a leaf: the indexes spread, with room for their names, and an
    // index of a hundred notes stays a tight head and doesn't take the picture (the developer's screenshot, 2026-11-15).
    .force("charge", forceManyBody<Placed>().strength((n) => (n.hub ? -520 : -32)).distanceMax(520))
    // A weak pull to the middle keeps what nothing links from drifting off.
    .force("x", forceX<Placed>(0).strength(0.05))
    .force("y", forceY<Placed>(0).strength(0.05))
    .force("collide", forceCollide<Placed>((n) => n.r + (n.hub ? 16 : 3.5)))
    .stop();
  sim.tick(300);
  return { sim, at: new Map(placed.map((p) => [p.name, p])) };
}

/** The part of the drawing that holds every node, with room for the labels. */
function fitOf(at: Map<string, Placed>): View {
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
  for (const p of at.values()) {
    x0 = Math.min(x0, p.x ?? 0);
    y0 = Math.min(y0, p.y ?? 0);
    x1 = Math.max(x1, p.x ?? 0);
    y1 = Math.max(y1, p.y ?? 0);
  }
  if (x0 > x1) return { x: -100, y: -100, w: 200, h: 200 };
  const pad = 48;
  // A lone node still needs a box of some size.
  return { x: x0 - pad, y: y0 - pad, w: Math.max(x1 - x0, 80) + 2 * pad, h: Math.max(y1 - y0, 80) + 2 * pad };
}

type Props = {
  notes: Note[];
  pane: NotesPane;
  /** The note open behind the graph, marked in it. */
  active: string | null;
  /** A note or a note was clicked: its page opens. */
  onOpen: (name: string) => void;
  /** An index was clicked: the pane shows it, and the graph stays. */
  onIndex: (name: string) => void;
  onClose: () => void;
};

export function NoteGraph({ notes, pane, active, onOpen, onIndex, onClose }: Props) {
  const graph = useMemo(() => graphOf(pane, notes), [pane, notes]);
  // The layout follows the graph's shape alone: a count or a title changing moves nothing.
  const shape = graph.nodes.map((n) => n.name).join("\n") + "\n\n" + graph.edges.map((e) => `${e.from}\t${e.to}`).join("\n");
  // The layout drawn, for the next one to start from and for the steps of a drag. Set as the page draws, never
  // inside `useMemo`: React's StrictMode (the dev build) runs that twice and keeps one, and a drag then moved
  // the layout thrown away (the developer, 2026-11-15: no drag on the desktop, a drag on the phone).
  const last = useRef<Layout | null>(null);
  const layout = useMemo(() => settle(graph, last.current?.at), [shape]);
  last.current = layout;
  const fit = useMemo(() => fitOf(layout.at), [layout]);

  /** The part shown, once I have moved or zoomed; until then the whole graph. */
  const [moved, setMoved] = useState<View | null>(null);
  const view = moved ?? fit;
  const zoom = fit.w / view.w;
  const [hover, setHover] = useState<string | null>(null);
  /** Bumped as the simulation steps, so the nodes are drawn where it has put them. */
  const [, setFrame] = useState(0);

  const svg = useRef<SVGSVGElement>(null);
  /** What the pointer holds: a node being dragged, or the background being panned. */
  const held = useRef<{ node?: string; x: number; y: number; view: View; far: boolean } | null>(null);
  /** The fingers down, by pointer; two of them pinch: how far apart they started, the view then, and the place in the drawing between them. */
  const fingers = useRef(new Map<number, { x: number; y: number }>());
  const pinch = useRef<{ apart: number; view: View; at: { x: number; y: number } } | null>(null);
  const raf = useRef(0);
  useEffect(() => () => cancelAnimationFrame(raf.current), []);

  /** Steps the simulation a frame at a time while it has energy left (a drag gives it some). */
  function run() {
    if (raf.current) return;
    const step = () => {
      const sim = last.current!.sim;
      sim.tick();
      setFrame((f) => f + 1);
      raf.current = sim.alpha() > sim.alphaMin() ? requestAnimationFrame(step) : 0;
    };
    raf.current = requestAnimationFrame(step);
  }

  /** Lets go of the node dragged, which goes where the forces put it, or of the background. */
  function letGo(): string | null {
    const h = held.current;
    held.current = null;
    const p = h?.node ? layout.at.get(h.node) : undefined;
    if (p && h?.far) {
      p.fx = p.fy = null;
      layout.sim.alphaTarget(0);
    }
    // Pressed and lifted in one place: a click or a tap on that node.
    return h?.node && !h.far ? h.node : null;
  }
  /**
   * A pointer lifted. A click on a node is told here, not by `onClick`: the
   * drawing takes hold of the pointer at the press (so a drag goes on past
   * its edge), and a mouse's click then goes to the drawing, not the node.
   */
  function lifted(e: { pointerId: number; type: string }) {
    svg.current?.releasePointerCapture?.(e.pointerId);
    fingers.current.delete(e.pointerId);
    pinch.current = null;
    const name = letGo();
    const node = name && e.type === "pointerup" ? graph.nodes.find((n) => n.name === name) : undefined;
    if (!node) return;
    if (node.kind === "top" || node.kind === "index") onIndex(node.name);
    else onOpen(node.name);
  }

  /** Drawing units to a pixel, and the pointer's place in the drawing. */
  function scaleNow(v: View): { s: number; rect: DOMRect } {
    const rect = svg.current!.getBoundingClientRect();
    return { s: Math.max(v.w / (rect.width || 1), v.h / (rect.height || 1)), rect };
  }
  function pointIn(v: View, e: { clientX: number; clientY: number }) {
    const { s, rect } = scaleNow(v);
    return { x: v.x + v.w / 2 + (e.clientX - rect.left - rect.width / 2) * s, y: v.y + v.h / 2 + (e.clientY - rect.top - rect.height / 2) * s };
  }

  const neighbours = useMemo(() => {
    const m = new Map<string, Set<string>>();
    const add = (a: string, b: string) => (m.get(a) ?? m.set(a, new Set()).get(a)!).add(b);
    for (const e of graph.edges) {
      add(e.from, e.to);
      add(e.to, e.from);
    }
    return m;
  }, [graph]);
  const lit = (name: string) => !hover || name === hover || !!neighbours.get(hover)?.has(name);

  const count = (kind: GraphNode["kind"]) => graph.nodes.filter((n) => n.kind === kind).length;
  const said = [
    [count("note"), t("1 note"), t("{n} notes", { n: count("note") })],
    [count("index"), t("1 index"), t("{n} indexes", { n: count("index") })],
  ]
    .filter(([n]) => n)
    .map(([n, one, many]) => (n === 1 ? one : many))
    .join(" · ");

  return (
    <div className={`absolute inset-0 ${LAYER.page} bg-bg`} data-note-graph>
      {graph.nodes.length === 0 ? (
        <p className="p-12 text-muted">{t("No notes yet.")}</p>
      ) : (
        <svg
          ref={svg}
          role="img"
          aria-label={t("The graph of notes")}
          className="size-full touch-none select-none"
          viewBox={`${view.x} ${view.y} ${view.w} ${view.h}`}
          onPointerDown={(e) => {
            const node = (e.target as Element).closest?.("[data-node]")?.getAttribute("data-node") ?? undefined;
            svg.current?.setPointerCapture?.(e.pointerId);
            fingers.current.set(e.pointerId, { x: e.clientX, y: e.clientY });
            if (fingers.current.size === 2) {
              // A second finger: whatever the first held is let go, and the two zoom.
              letGo();
              const [a, b] = [...fingers.current.values()];
              pinch.current = { apart: Math.hypot(a.x - b.x, a.y - b.y) || 1, view, at: pointIn(view, { clientX: (a.x + b.x) / 2, clientY: (a.y + b.y) / 2 }) };
              return;
            }
            held.current = { node, x: e.clientX, y: e.clientY, view, far: false };
          }}
          onPointerMove={(e) => {
            if (fingers.current.has(e.pointerId)) fingers.current.set(e.pointerId, { x: e.clientX, y: e.clientY });
            const two = pinch.current;
            if (two && fingers.current.size === 2) {
              // What was between the fingers stays between them, as they part or close and as they move.
              const [a, b] = [...fingers.current.values()];
              const w = Math.min(Math.max((two.view.w * two.apart) / (Math.hypot(a.x - b.x, a.y - b.y) || 1), fit.w / 12), fit.w * 3);
              const next = { x: 0, y: 0, w, h: (two.view.h * w) / two.view.w };
              const { s, rect } = scaleNow(next);
              next.x = two.at.x - w / 2 - ((a.x + b.x) / 2 - rect.left - rect.width / 2) * s;
              next.y = two.at.y - next.h / 2 - ((a.y + b.y) / 2 - rect.top - rect.height / 2) * s;
              setMoved(next);
              return;
            }
            const h = held.current;
            if (!h) return;
            if (!h.far && Math.hypot(e.clientX - h.x, e.clientY - h.y) < 4) return;
            h.far = true;
            if (h.node) {
              // The node follows the pointer, and the rest gives way around it.
              const p = layout.at.get(h.node);
              if (!p) return;
              const to = pointIn(view, e);
              p.fx = to.x;
              p.fy = to.y;
              layout.sim.alphaTarget(0.3);
              run();
            } else {
              const { s } = scaleNow(h.view);
              setMoved({ ...h.view, x: h.view.x - (e.clientX - h.x) * s, y: h.view.y - (e.clientY - h.y) * s });
            }
          }}
          onPointerUp={lifted}
          onPointerCancel={lifted}
          onWheel={(e) => {
            // Towards the pointer: what is under it stays under it.
            const by = Math.exp(e.deltaY * 0.0015);
            const w = Math.min(Math.max(view.w * by, fit.w / 12), fit.w * 3);
            const f = w / view.w;
            const p = pointIn(view, e);
            setMoved({ x: p.x - (p.x - view.x) * f, y: p.y - (p.y - view.y) * f, w, h: view.h * f });
          }}
          onDoubleClick={(e) => {
            if (!(e.target as Element).closest?.("[data-node]")) setMoved(null);
          }}
        >
          <g className="stroke-line" strokeWidth={1}>
            {graph.edges.map((e) => {
              const a = layout.at.get(e.from);
              const b = layout.at.get(e.to);
              if (!a || !b) return null;
              const on = !!hover && (e.from === hover || e.to === hover);
              const note = e.kind === "note";
              return (
                <line
                  key={`${e.kind ?? "index"}\t${e.from}\t${e.to}`}
                  data-edge={e.kind ?? "index"}
                  x1={a.x}
                  y1={a.y}
                  x2={b.x}
                  y2={b.y}
                  className={on ? "stroke-accent" : undefined}
                  strokeDasharray={note ? "3 3" : undefined}
                  opacity={hover && !on ? 0.25 : note && !on ? 0.5 : 1}
                />
              );
            })}
          </g>
          {graph.nodes.map((n) => {
            const p = layout.at.get(n.name);
            if (!p) return null;
            const hub = n.kind === "top" || n.kind === "index";
            const on = lit(n.name);
            const labelled = hub || graph.nodes.length <= FEW || zoom >= LABEL_ZOOM || (!!hover && on) || n.name === active;
            return (
              <g
                key={n.name}
                data-node={n.name}
                data-kind={n.kind}
                role="button"
                aria-label={hub ? t("{title}, an index: show it in the pane", { title: n.title }) : t("Open {title}", { title: n.title })}
                className="cursor-pointer"
                transform={`translate(${p.x ?? 0} ${p.y ?? 0})`}
                opacity={on ? 1 : 0.2}
                onPointerEnter={() => !held.current && setHover(n.name)}
                onPointerLeave={() => setHover((h) => (h === n.name ? null : h))}
              >
                {/* Logs waiting in New: a ring, in the warning colour once one is stale, as the pane's count. */}
                {n.waiting > 0 && (
                  <circle r={p.r + 3} fill="none" strokeWidth={1.5} className={n.stale ? "stroke-warning" : "stroke-accent"}>
                    <title>{t("{n} waiting in New", { n: n.waiting })}</title>
                  </circle>
                )}
                <circle
                  r={p.r}
                  className={n.kind === "top" ? "fill-accent" : n.kind === "index" ? "fill-fg" : undefined}
                  style={n.kind === "note" ? { fill: noteColor(n.color) } : undefined}
                  stroke={n.name === active ? "var(--color-fg)" : undefined}
                  strokeWidth={n.name === active ? 1.5 : undefined}
                />
                {labelled && (
                  <text
                    y={p.r + (hub ? 12 : 10)}
                    textAnchor="middle"
                    fontSize={hub ? 10 : 8}
                    fontWeight={hub ? 600 : 400}
                    className={hub || n.name === hover || n.name === active ? "fill-fg" : "fill-muted"}
                    // The page's colour behind the letters, so a label reads where it lies over an edge.
                    style={{ paintOrder: "stroke", stroke: "var(--color-bg)", strokeWidth: 3, strokeLinejoin: "round" }}
                  >
                    {n.title}
                  </text>
                )}
              </g>
            );
          })}
        </svg>
      )}
      <p className={`pointer-events-none absolute text-xs text-muted ${isPhone ? "top-4 left-4" : "top-4 left-5"}`}>{said}</p>
      <button title={t("Close the graph (Esc)")} aria-label={t("Close the graph")} className={`absolute grid place-items-center rounded-full text-muted hover:bg-hover hover:text-fg ${isPhone ? "top-1 right-1 size-12" : "top-3 right-3 size-8"}`} onClick={onClose}>
        <X size={isPhone ? 22 : 18} />
      </button>
    </div>
  );
}
