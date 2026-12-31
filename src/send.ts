import { type EditorState, Facet, Prec, StateEffect, StateField } from "@codemirror/state";
import { type Command, Decoration, type DecorationSet, EditorView, ViewPlugin, type ViewUpdate, WidgetType, keymap } from "@codemirror/view";
import { agentId, agentName, asideAt, asked, fileDate, askHere, askingAt, justSparkled, markerLine, replyAsk, newEntryAt, sending, takeBackAsk, openThreadEntry, postMarker, postRange, setAuthors, threadScope } from "./entries";

/** Whether the entry whose marker starts at `from` has replies: a thread to open. */
const hasReplies = (state: EditorState, from: number) => (postRange(state, from)?.replies ?? 0) > 0;
import { type Away, away, subscribe } from "./online";
import { msg, t } from "./i18n";

/** Lucide's "send-horizontal", at the button's text size. */
const PLANE =
  '<svg viewBox="0 0 24 24" width="1.1em" height="1.1em" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3.714 3.048a.498.498 0 0 0-.683.627l2.843 7.627a2 2 0 0 1 0 1.396l-2.842 7.627a.498.498 0 0 0 .682.627l18-8.5a.5.5 0 0 0 0-.904z"/><path d="M6 12h16"/></svg>';

// Send: the agent answers a request only once I send it (the developer,
// 2026-11-05: "agent is answering before I finish"). Enter stays a new
// line, so a request can be as long as I like. Send marks the post the
// request ends in `sent` in its marker (`<!-- reply 21:28 sent -->`), which
// the pod reads from the synced day, offline or not.
//
// Which posts wait for Send is found by the core, as the pod finds its
// requests (`agent_requests` in src-tauri, `requests::unanswered` in the
// core), so the button shows exactly when Send would wake the agent: a `//`
// line of mine, or my reply in a thread it is in.
//
// Tab in a post with Send goes to its button (the developer, 2026-11-06:
// the button stays at the right of its own row, reached by key); Enter
// there sends, and Escape or Tab comes back to the text.

/**
 * A request waiting for Send: its thread, the post it ends in (0 the
 * entry's text, `n` its reply `n - 1`), and whether it has a `//` line
 * (asked outright: not offered as a note).
 */
export type Unsent = { entry: number; created: string; post: number; asked: boolean };

/**
 * A journal with no pod has no one to answer a request (docs/epics/
 * beta-first-start.md, The plan): where one is asked outright (`//`), a
 * quiet row says the assistant needs a pod and this opens the way to one
 * (App.tsx: settings' Pod, the join's form). `null`: the journal has a pod,
 * or it isn't known yet.
 *
 * Where an agent program is found on this computer the way is to one of
 * those instead, with words of its own (`words`; App.tsx opens the offer,
 * `LocalAgentOffer`): it needs no pod.
 */
const NEEDS_POD = msg("The AI assistant needs a pod…");
let wayToPod: (() => void) | null = null;
let wayWords = NEEDS_POD;
export function setWayToPod(open: (() => void) | null, words: string = t(NEEDS_POD)) {
  wayToPod = open;
  wayWords = words;
}
/** Whom the requests are found for with no pod: the first agent's id, with no name, so only a `//` line asks. */
const NO_ONE = "a1";
const needsPod = (state: EditorState) => wayToPod !== null && !agentId(state);

/** Finds the requests in a day's text waiting for Send, for the agent `agent`. */
export type FindUnsent = (text: string, agent: string, name: string) => Promise<Unsent[]>;

const finder = Facet.define<FindUnsent, FindUnsent | null>({ combine: (values) => values[0] ?? null });

const setUnsent = StateEffect.define<Unsent[]>();
/** The pod out of reach, or back (online.ts). */
const setOffline = StateEffect.define<Away>();

/** How long typing rests before the requests are looked for again. */
const LOOK_AFTER_MS = 150;

class SendWidget extends WidgetType {
  constructor(
    readonly unsent: Unsent,
    /** The pod can't be reached: it is asked once it is back. `"full"`: for want of room on the service. */
    readonly offline: Away = false,
    /** The journal has no pod: the row says the assistant needs one, and leads to it. */
    readonly noPod = false,
    /** Made a request by the sparkle beside "Reply…": the pressed one takes that back, in the day (`takeBackAsk`). */
    readonly marked = false,
  ) {
    super();
  }

  eq(other: SendWidget) {
    return this.offline === other.offline && this.noPod === other.noPod && this.marked === other.marked && JSON.stringify(this.unsent) === JSON.stringify(other.unsent);
  }

  toDOM(view: EditorView) {
    if (this.noPod) {
      // Quiet, and gone for good at "Just a log": the app works with no pod, and `//` may be mine to keep.
      const row = document.createElement("div");
      row.className = "cm-send-row";
      const note = row.appendChild(document.createElement("button"));
      note.className = "cm-send-note";
      note.textContent = t("Just a log");
      note.title = t("Keep it as a log");
      note.addEventListener("mousedown", (e) => e.preventDefault());
      note.addEventListener("click", () => setAside(view, this.unsent));
      const button = row.appendChild(document.createElement("button"));
      button.className = "cm-send cm-send-offline";
      // No tooltip: it stayed over the settings the click opens (seen in the window, 2026-11-30).
      button.textContent = wayWords;
      button.dataset.post = postKey(this.unsent);
      button.addEventListener("mousedown", (e) => e.preventDefault());
      button.addEventListener("click", () => wayToPod?.());
      return row;
    }
    // A row of its own under the post, the button at its right end, as a
    // message box has Send (Slack, email): filled, with a paper plane. It
    // says whom it wakes, "Ask Iris" (the developer, 2026-11-06: "Send"
    // read as saving a reply). Any request may be a note: the pressed
    // sparkle beside it, pressed again, makes it so and the row goes.
    const row = document.createElement("div");
    row.className = "cm-send-row";
    const name = agentName(view.state);
    // The pressed sparkle, where the one to press is beside "Reply…" (entries.ts): a press makes the
    // post a log again. The words "Just a log" stood here until 2026-12-25. For a request asked
    // outright too (`//`, the agent's name): a line naming the agent isn't always for it.
    row.appendChild(
      replyAsk(view, true, () => {
        // The sparkle's word goes out of the marker again: the press is undone, and nothing is kept aside.
        const span = this.marked ? postMarker(view.state, this.unsent.entry, this.unsent.created, this.unsent.post) : null;
        if (span) takeBackAsk(view, span.from);
        else setAside(view, this.unsent);
      }),
    );
    const button = row.appendChild(document.createElement("button"));
    // Offline, it still sends: the post is marked sent here and the pod
    // answers once the file reaches it (the developer, 2026-11-10: "ask
    // again once back online"), so it says that, muted.
    button.className = this.offline ? "cm-send cm-send-offline" : "cm-send";
    const who = name ? escapeHtml(name) : null;
    const full = this.offline === "full";
    button.title = full
      ? name !== null ? t("The service is full: {name} answers once your pod starts", { name }) : t("The service is full: the agent answers once your pod starts")
      : this.offline
        ? name !== null ? t("Offline: {name} answers once the pod is back", { name }) : t("Offline: the agent answers once the pod is back")
        : name
          ? t("Send to {name}", { name })
          : t("Send to the agent");
    const ask = full
      ? who ? t("Ask {who} once the service has room", { who }) : t("Ask the agent once the service has room")
      : this.offline
        ? who ? t("Ask {who} once back online", { who }) : t("Ask the agent once back online")
        : who ? t("Ask {who}", { who }) : t("Ask the agent");
    button.innerHTML = `${PLANE}<span>${ask}</span>`;
    button.dataset.post = postKey(this.unsent);
    // Keep the cursor where it is.
    button.addEventListener("mousedown", (e) => e.preventDefault());
    button.addEventListener("click", () => {
      // The second tap of a double tap on the sparkle, which stood here a moment ago (entries.ts).
      if (justSparkled()) return;
      const focused = document.activeElement === button;
      send(view, this.unsent);
      // Reached by Tab: back to the text, where the cursor was.
      if (focused) view.focus();
    });
    button.addEventListener("keydown", (e) => {
      if (e.key === "Escape" || e.key === "Tab") {
        e.preventDefault();
        view.focus();
      }
    });
    return row;
  }

  ignoreEvent() {
    return true;
  }
}

/** Marks the post `sent`, so the pod answers it. */
export function send(view: EditorView, unsent: Unsent): boolean {
  const span = postMarker(view.state, unsent.entry, unsent.created, unsent.post);
  if (!span) return false;
  const { created, edited, rest, kind } = span.marker;
  if (rest.split(" ").includes("sent")) return false;
  const insert = markerLine(created, edited, rest ? `${rest} sent` : "sent", kind);
  view.dispatch({ changes: { from: span.from, to: span.to, insert }, effects: [setUnsent.of(view.state.field(unsentField).list.filter((u) => u !== unsent)), asked.of({ entry: unsent.entry, created: unsent.created, post: unsent.post })], annotations: sending.of(true) });
  return true;
}

// The pressed sparkle of a request not made by a sparkle ("Just a log" until 2026-12-25) sets the Ask
// aside and changes nothing in the day (the developer, 2026-11-21: "it should not change the data"; it
// wrote `note` in the post's marker until then, which the core still reads, `requests::NOTE`). The agent
// answers only what is sent, so an unsent post is a note already; the row is what goes. Kept on this
// device by the post: its file, its thread, its place and its own time. Until 2026-12-25 by its words
// too, so a post switched off came on again at the next letter typed in it: a switch stays where I put
// it while I go on writing, until the sparkle is pressed again (`takeBackAside`).
const ASIDE_KEY = "todayd:asks-set-aside";
const ASIDE_KEPT = 300;
const aside: Set<string> = (() => {
  try {
    return new Set<string>(JSON.parse(localStorage.getItem(ASIDE_KEY) ?? "[]"));
  } catch {
    return new Set<string>();
  }
})();

/** The request's post, by its file (a day, a note's thread), its thread, its place in it and its own time; `null` if it isn't there. */
function asideKey(state: EditorState, unsent: Unsent): string | null {
  const marker = postMarker(state, unsent.entry, unsent.created, unsent.post);
  if (!marker) return null;
  return `${state.facet(fileDate)}|${unsent.created}|${unsent.post}|${marker.marker.created}`;
}

/** Forgets every request set aside (tests, each starting clean). */
export function forgetAsides() {
  aside.clear();
}

/** Whether this request was set aside. */
const isAside = (state: EditorState, unsent: Unsent) => {
  const key = asideKey(state, unsent);
  return key !== null && aside.has(key);
};

/**
 * Whether the request's last post was made one by its header's sparkle (`ask` in its marker,
 * `askNow` in entries.ts): I asked for the row there, so it shows in the day view too, under a
 * reply as under an entry, and nothing set aside before hides it.
 */
const marked = (state: EditorState, unsent: Unsent) => postMarker(state, unsent.entry, unsent.created, unsent.post)?.marker.rest.split(" ").includes("ask") ?? false;

/** Set aside, and not asked for again by the sparkle. */
const hidden = (state: EditorState, unsent: Unsent) => !marked(state, unsent) && isAside(state, unsent);

/** Set aside no more: the sparkle beside "Reply…" switched the request on again (`asideAt`). */
function takeBackAside(view: EditorView, from: number) {
  for (const unsent of unsentShown(view.state)) {
    if (postMarker(view.state, unsent.entry, unsent.created, unsent.post)?.from !== from) continue;
    const key = asideKey(view.state, unsent);
    if (key === null || !aside.delete(key)) continue;
    try {
      localStorage.setItem(ASIDE_KEY, JSON.stringify([...aside].slice(-ASIDE_KEPT)));
    } catch {
      // Kept for this run only.
    }
    view.dispatch({ effects: setAsideNow.of(null) });
  }
}

/** Redraws the rows after one is set aside. */
const setAsideNow = StateEffect.define<null>();

/** Set aside: the row goes, on this device; the day is left as it is. */
export function setAside(view: EditorView, unsent: Unsent): boolean {
  const key = asideKey(view.state, unsent);
  if (key === null) return false;
  aside.delete(key);
  aside.add(key);
  try {
    localStorage.setItem(ASIDE_KEY, JSON.stringify([...aside].slice(-ASIDE_KEPT)));
  } catch {
    // Kept for this run only.
  }
  view.dispatch({ effects: setAsideNow.of(null) });
  return true;
}

const escapeHtml = (text: string) => text.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);

const postKey = (u: Unsent) => `${u.entry}-${u.created}-${u.post}`;

/**
 * A post's marker start and the end of its last line of text, if it is
 * there; or of the blank line after it the cursor is on, so the button stays
 * under what I am writing (the developer, 2026-11-11: after Enter the button
 * sat above the new line, as if Enter had sent the reply). Not onto the line
 * where the new entry's header is up (`newEntryAt`): that line is the next
 * entry's, and the row under it read as that entry's (the developer,
 * 2026-12-13: the sparkle on the last log "enabled the button on the next").
 */
function postSpan(state: EditorState, unsent: Unsent): { from: number; end: number } | null {
  const span = postMarker(state, unsent.entry, unsent.created, unsent.post);
  if (!span) return null;
  const head = state.selection.main.head;
  const fresh = state.facet(newEntryAt);
  let line = state.doc.lineAt(span.to);
  let end = line.to;
  for (let n = line.number + 1; n <= state.doc.lines; n++) {
    line = state.doc.line(n);
    if (line.text.startsWith("<!-- ")) break;
    if (line.text.trim() || (head >= line.from && head <= line.to && (fresh === null || line.from < fresh))) end = line.to;
  }
  return { from: span.from, end };
}

function decorate(state: EditorState, list: Unsent[], offline: Away): DecorationSet {
  const marks = [];
  // A reply's row is its thread view's, never the day log's (the developer, 2026-11-21: Ask is the
  // thread's); there only its own posts' (another thread's, its post hidden, stood at the view's
  // top). The day view keeps one: a new entry's own request with no replies yet, no thread to open.
  const scope = threadScope(state);
  for (const unsent of list) {
    const span = postSpan(state, unsent);
    if (!span) continue;
    const sparkled = marked(state, unsent);
    if (scope ? span.from < scope.from || span.from >= scope.to : !sparkled && (unsent.post > 0 || hasReplies(state, span.from))) continue;
    if (hidden(state, unsent)) continue;
    const noPod = needsPod(state);
    // With no pod only what is asked outright gets the row.
    if (noPod && !unsent.asked) continue;
    marks.push(Decoration.widget({ widget: new SendWidget(unsent, offline, noPod, sparkled), block: true, side: 1 }).range(span.end));
  }
  return Decoration.set(marks, true);
}

/** Tab with the cursor in a post that has Send: focuses its button. */
export const focusSend: Command = (view) => {
  const { state } = view;
  const { head, empty } = state.selection.main;
  if (!empty) return false;
  for (const unsent of unsentShown(state)) {
    const span = postSpan(state, unsent);
    if (!span || head < span.from || head > span.end || hidden(state, unsent)) continue;
    const button = view.dom.querySelector<HTMLButtonElement>(`.cm-send[data-post="${postKey(unsent)}"]`);
    if (!button) return false;
    button.focus();
    return true;
  }
  return false;
};

const unsentField = StateField.define<{ list: Unsent[]; offline: Away; decorations: DecorationSet }>({
  create: () => ({ list: [], offline: away(), decorations: Decoration.none }),
  update(value, tr) {
    let { list, offline } = value;
    let redraw = false;
    for (const e of tr.effects) {
      if (e.is(setUnsent)) list = e.value;
      if (e.is(setOffline)) offline = e.value;
      if (e.is(setAsideNow)) redraw = true;
    }
    // The cursor moving on or off a blank line under a post moves its button; a thread opened or closed shows others.
    const thread = openThreadEntry(tr.state) !== openThreadEntry(tr.startState);
    // The new entry's header going up or down moves the row under the last post.
    const fresh = tr.state.facet(newEntryAt) !== tr.startState.facet(newEntryAt);
    if (list === value.list && offline === value.offline && !tr.docChanged && !tr.selection && !thread && !redraw && !fresh) return value;
    return { list, offline, decorations: decorate(tr.state, list, offline) };
  },
  provide: (field) => EditorView.decorations.from(field, (value) => value.decorations),
});

const looker = ViewPlugin.fromClass(
  class {
    timer: ReturnType<typeof setTimeout> | null = null;
    /** Each look's number: an older look's answer is dropped. */
    looks = 0;

    stopOnline: () => void;

    constructor(readonly view: EditorView) {
      this.schedule(0);
      // The button's words follow the pod's reach.
      this.stopOnline = subscribe(() => {
        if (view.state.field(unsentField).offline !== away()) view.dispatch({ effects: setOffline.of(away()) });
      });
    }

    update(u: ViewUpdate) {
      if (u.docChanged || u.transactions.some((tr) => tr.effects.some((e) => e.is(setAuthors)))) this.schedule(LOOK_AFTER_MS);
    }

    schedule(ms: number) {
      if (this.timer) clearTimeout(this.timer);
      this.timer = setTimeout(() => this.look(), ms);
    }

    async look() {
      this.timer = null;
      const { state } = this.view;
      const find = state.facet(finder);
      const agent = agentId(state) ?? (wayToPod ? NO_ONE : null);
      const look = ++this.looks;
      let list: Unsent[] = [];
      if (find && agent && !state.readOnly) {
        try {
          list = await find(state.doc.toString(), agent, agentName(state) ?? "");
        } catch {
          list = [];
        }
      }
      if (look !== this.looks || !this.view.dom.isConnected) return;
      const was = this.view.state.field(unsentField).list;
      if (JSON.stringify(was) !== JSON.stringify(list)) this.view.dispatch({ effects: setUnsent.of(list) });
    }

    destroy() {
      if (this.timer) clearTimeout(this.timer);
      this.looks++;
      this.stopOnline();
    }
  },
);

/** Send under each request waiting for it, on today; `find` asks the core which those are. */
export function sendButtons(find: FindUnsent) {
  // Above Tab's indent; a table's Tab (tables.ts) comes first.
  // Where the posts waiting for Ask start: their thread's foot then offers no "Reply…" (entries.ts).
  const asking = askingAt.compute([unsentField, "doc"], (state) =>
    state.field(unsentField).list.flatMap((u) => (hidden(state, u) ? [] : (postMarker(state, u.entry, u.created, u.post)?.from ?? []))),
  );
  // And where those set aside start: there the sparkle beside "Reply…" brings the row back.
  const asides = asideAt.compute([unsentField, "doc"], (state) => ({
    at: state.field(unsentField).list.flatMap((u) => (hidden(state, u) ? (postMarker(state, u.entry, u.created, u.post)?.from ?? []) : [])),
    back: takeBackAside,
  }));
  return [
    finder.of(find),
    unsentField,
    asking,
    asides,
    looker,
    Prec.high(
      keymap.of([
        { key: "Tab", run: focusSend },
        { key: "Alt-Enter", run: (view) => sendHere(view) || askHere(view) },
      ]),
    ),
  ];
}

/**
 * Alt+Enter with the cursor in a post whose request waits for Ask (a trigger in it, the
 * sparkle pressed, a reply in a thread the agent is in): sends it, as its button would.
 */
export const sendHere: Command = (view) => {
  const { state } = view;
  const head = state.selection.main.head;
  for (const unsent of unsentShown(state)) {
    const span = postSpan(state, unsent);
    if (span && head >= span.from && head <= span.end) return send(view, unsent);
  }
  return false;
};

/** The requests drawn with Send now. */
export function unsentShown(state: EditorState): Unsent[] {
  return state.field(unsentField, false)?.list ?? [];
}
