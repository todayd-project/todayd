import { useEffect, useRef, useState } from "react";
import type { EditorView } from "@codemirror/view";
import { ArrowLeft, BookOpen, Check, FileText, Link2, LoaderCircle, MessageSquareQuote, NotebookPen, SquareArrowOutUpRight, Trash2, Undo2 } from "lucide-react";
import { api, isApiError, type Article, type ArticlePage, type DayLink, type LinkFrom, type SectionView } from "./api";
import { ARTICLES_CHANGED, articleLink, articleSectionLink, minutes, plain, setKept, setOnWeb, setReadable } from "./articles";
import { commentQuote, selectionIn } from "./comment";
import { copyText } from "./copylink";
import { ask } from "./dialog";
import { isPhone } from "./device";
import { Editor } from "./Editor";
import { t } from "./i18n";
import { FLOW } from "./flow";
import type { JournalFile } from "./memory";
import { landingLine, type Passage, withPassage } from "./passage";
import { SearchField } from "./Search";
import { revealLine } from "./searchmarks";
import { LAYER } from "./layers";

// The reader (docs/epics/reader.md): an article kept in the journal read in
// the app, and the list of them. Both lie over the page, as the graph of
// notes does, so the day or note under them is as I left it when I go back.
// Not a tab: the list is reached from an article, a link's menu, search and
// a link to `articles/`.

/** What the reader shows: an article, the list, or a page being fetched at my asking ("Read here"). */
export type Reading = { article: string; section?: string; passage?: Passage } | { list: true } | { fetching: string };

/** Asks Rust which addresses have a kept article, and which pages were judged readable: at a journal's open, after a sync, after one is kept or deleted. */
export async function refreshKept(): Promise<void> {
  try {
    const [kept, readable, onWeb] = await Promise.all([api.keptArticles(), api.readablePages(), api.webArticles()]);
    setKept(kept);
    setReadable(readable);
    setOnWeb(onWeb);
  } catch {
    // No journal open: nothing is kept.
    setKept({});
    setReadable([]);
    setOnWeb([]);
  }
}

/** The text's column, as the editor's own (Editor.tsx's theme), at the reader's width. */
const COLUMN = `mx-auto w-full max-w-(--page-width) ${isPhone ? "px-[13px]" : "px-(--page-gutter)"}`;
const QUIET = "flex shrink-0 items-center gap-1.5 rounded px-2 py-1 text-sm text-muted hover:bg-hover hover:text-fg";

/** How long an article is open before reaching its end counts as reading it: one opened by mistake isn't read. */
const READ_AFTER_MS = 4000;

/** The least the place mark is tall, in pixels: an hour's read would leave a speck. */
const MARK_MIN = 28;

/**
 * Where the place mark sits in a window `seen` tall over a text `all` tall, scrolled `top` down: a
 * scrollbar's thumb, its length the share of the text in sight and its place how far I have read.
 * None for a text that fits.
 */
export function placeMark(top: number, seen: number, all: number): { top: number; height: number } | null {
  if (seen <= 0 || all <= seen + 1) return null;
  const height = Math.min(seen, Math.max(MARK_MIN, (seen * seen) / all));
  const share = Math.min(1, Math.max(0, top / (all - seen)));
  return { top: share * (seen - height), height };
}

interface LayerProps {
  /** What is open, the last on top; never empty. */
  stack: Reading[];
  /** One step back: to what was under, or out of the reader. */
  onBack: () => void;
  /** Opens another over this one. */
  onOpen: (next: Reading) => void;
  /** Puts another in this one's place (a page fetched becomes its article). */
  onReplace: (next: Reading) => void;
  dark: boolean;
  sectionView: SectionView;
  onSectionView: (view: SectionView) => void;
  /** Opens search, from the Articles page's field (ASK-2). */
  onSearch?: () => void;
  /** A link in an article to a day or a note: the reader closes and it opens. */
  onDayLink: (link: DayLink) => void;
  onFileLink: (file: JournalFile) => void;
  /** A Linked from row, or the post an article came from. */
  onOpenFrom: (path: string) => void;
  /**
   * A passage quoted from an article, its link under the quote (`commentQuote`): posted on today while I read on.
   * `at`: where on the screen the page says so, when it isn't by the selection (a phone's chip, pressed).
   */
  onQuote: (text: string, at?: { x: number; y: number }) => void;
  onError: (message: string) => void;
}

/** The reader, over the page. */
export function ReaderLayer(props: LayerProps) {
  const top = props.stack[props.stack.length - 1];
  const back = props.stack.length > 1 ? t("Back") : t("Close");
  return (
    <div className={`absolute inset-0 ${LAYER.page} flex flex-col bg-bg`} data-reader>
      {"article" in top ? (
        <ArticleReader key={top.article} name={top.article} section={top.section} passage={top.passage} back={back} underList={props.stack.length > 1 && "list" in props.stack[props.stack.length - 2]} {...props} />
      ) : "list" in top ? (
        <ArticleList back={back} {...props} />
      ) : (
        <Fetching key={top.fetching} url={top.fetching} back={back} {...props} />
      )}
    </div>
  );
}

/** Asks before an article is deleted: the copy goes for good, and its page may be gone from the web by now. */
const askDelete = (title: string) => ask({ title: t("Delete this article?"), message: t("“{title}” is deleted from the journal. Its page stays on the web, and the links to it open there.", { title }), ok: t("Delete"), cancel: t("Keep it") });

function Back({ word, onBack }: { word: string; onBack: () => void }) {
  return (
    <button data-reader-back className={`${QUIET} -ml-2`} onClick={onBack}>
      <ArrowLeft size={14} /> {word}
    </button>
  );
}

/** A page being kept at my asking: the pod fetches it, which takes a moment; then its article, or why it can't be read here. */
function Fetching({ url, back, onBack, onReplace, onError }: LayerProps & { url: string; back: string }) {
  const [why, setWhy] = useState<string | null>(null);
  useEffect(() => {
    let gone = false;
    api
      .keepArticle(url)
      .then(async (kept) => {
        if (gone) return;
        if (!kept.name) return setWhy(kept.why ?? t("This page can't be read here"));
        await refreshKept();
        if (!gone) onReplace({ article: kept.name });
      })
      .catch((e) => !gone && setWhy(isApiError(e) ? e.message : String(e)));
    return () => {
      gone = true;
    };
  }, [url]);
  let host = url;
  try {
    host = new URL(url).hostname.replace(/^www\./, "");
  } catch {
    // As written.
  }
  return (
    <>
      <header className={`${COLUMN} pt-3`}>
        <Back word={back} onBack={onBack} />
      </header>
      <div className={`${COLUMN} pt-10`}>
        {why === null ? (
          // Under way, and said to be: a line alone read as an error (the developer, 2026-12-05).
          <div data-fetching role="status" className="flex items-start gap-3">
            <LoaderCircle size={18} className="mt-0.5 shrink-0 animate-spin text-accent" aria-hidden />
            <div className="min-w-0">
              <p className="text-fg">{t("Fetching the page from {host}…", { host })}</p>
              <p className="mt-1 text-sm text-muted">{t("Its text and pictures are being kept in your journal as an article. It opens here in a few seconds.")}</p>
            </div>
          </div>
        ) : (
          <>
            <p data-refused className="text-fg">
              {why}.
            </p>
            <button className="mt-4 flex items-center gap-2 rounded bg-hover px-3 py-1 text-fg hover:bg-line" onClick={() => void api.openLink(url).then(onBack, (e) => onError(isApiError(e) ? e.message : String(e)))}>
              <SquareArrowOutUpRight size={14} /> {t("Open in browser")}
            </button>
          </>
        )}
      </div>
    </>
  );
}

/** An article's line under its title: where it is from (the way to its page in the browser), who wrote it, when, how long. */
function Source({ page, onError }: { page: ArticlePage; onError: (message: string) => void }) {
  const { meta } = page;
  const parts = [meta.author && meta.author !== meta.site ? meta.author : "", meta.published ?? "", minutes(page.minutes)].filter(Boolean);
  return (
    <p className="mt-2 flex flex-wrap items-center gap-x-2 gap-y-1 text-sm text-muted">
      <button data-source-page className="flex items-center gap-1 font-medium text-fg hover:text-accent" title={t("Open in browser: {url}", { url: meta.url })} onClick={() => void api.openLink(meta.url).catch((e) => onError(isApiError(e) ? e.message : String(e)))}>
        {meta.site || meta.url} <SquareArrowOutUpRight size={12} aria-label={t("Open in browser")} />
      </button>
      {parts.map((part) => (
        <span key={part}>· {part}</span>
      ))}
      {meta.lost > 0 && (
        <span data-figures-lost title={t("Charts the page draws itself, or pictures that couldn't be fetched: they are on the page, in the browser")}>
          · {meta.lost === 1 ? t("1 figure not kept") : t("{n} figures not kept", { n: meta.lost })}
        </span>
      )}
      {meta.paid && (
        <span data-may-be-cut title={t("The page says it isn't free to read: what was fetched may be its opening only")}>
          · {t("may be cut short")}
        </span>
      )}
    </p>
  );
}

/** How far under a selection's last line the phone's chip sits, in pixels: clear of the handles Android hangs from its ends. */
const CHIP_BELOW = 30;

/** How long the chip outlives its selection, in ms: a tap on it may drop the selection before it lands. */
const CHIP_STAYS_MS = 300;

function ArticleReader({ name, section, passage, back, underList, onBack, onOpen, dark, sectionView, onSectionView, onDayLink, onFileLink, onOpenFrom, onQuote, onError }: LayerProps & { name: string; section?: string; passage?: Passage; back: string; underList: boolean }) {
  const [page, setPage] = useState<ArticlePage | null>(null);
  const [gone, setGone] = useState(false);
  const [all, setAll] = useState<Article[]>([]);
  const [from, setFrom] = useState<LinkFrom[]>([]);
  const [read, setRead] = useState(false);
  /** Copy link just pressed: it says so for a moment. */
  const [copied, setCopied] = useState(false);
  const viewRef = useRef<EditorView | null>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const mark = useRef<HTMLDivElement>(null);
  const opened = useRef(Date.now());
  const fail = (e: unknown) => onError(isApiError(e) ? e.message : String(e));
  /** A phone's chip by the selection: where it sits in the scrolled text, and what it would quote. */
  const [chip, setChip] = useState<{ top: number; left: number } | null>(null);
  const picked = useRef<{ quote: string; heading: string | null } | null>(null);

  useEffect(() => {
    let left = false;
    // Just kept, its file may be a sync away: asked for again a few times before it is said to be missing.
    const load = (tries: number) =>
      api.readArticle(name).then(
        (page) => {
          if (left) return;
          setPage(page);
          setRead(page.meta.read !== null);
        },
        (e) => {
          if (left) return;
          if (isApiError(e) && e.kind === "not_found" && tries > 0) return void window.setTimeout(() => !left && void load(tries - 1), 500);
          setGone(true);
        },
      );
    void load(10);
    void api.articles().then((all) => !left && setAll(all), () => undefined);
    void api.articleLinks(name).then((from) => !left && setFrom(from), () => undefined);
    return () => {
      left = true;
    };
  }, [name]);

  /** Read once its end has been in sight, a while after it was opened. */
  const atEnd = () => {
    const box = scroller.current;
    if (!box || !page || read) return;
    if (box.scrollTop + box.clientHeight < box.scrollHeight - 120) return;
    const wait = READ_AFTER_MS - (Date.now() - opened.current);
    if (wait > 0) return void window.setTimeout(atEnd, wait);
    setRead(true);
    api
      .setArticleRead(name, true)
      .then(() => api.articles())
      .then(setAll)
      .then(() => window.dispatchEvent(new CustomEvent(ARTICLES_CHANGED)))
      .catch(fail);
  };
  // An article shorter than the window has its end in sight from the start.
  useEffect(() => {
    if (!page) return;
    const timer = window.setTimeout(atEnd, 300);
    return () => window.clearTimeout(timer);
  }, [page]);

  /**
   * The place mark follows the scroll (a phone draws no scrollbar: the developer, 2026-12-10, "I want
   * to know my reading progress"). Set on the element itself: a render per scrolled frame would be felt.
   */
  const place = () => {
    const box = scroller.current;
    const el = mark.current;
    if (!box || !el) return;
    const at = placeMark(box.scrollTop, box.clientHeight, box.scrollHeight);
    el.style.display = at ? "" : "none";
    if (at) {
      el.style.height = `${at.height}px`;
      el.style.transform = `translateY(${at.top}px)`;
    }
  };
  // The text's height changes with no scroll: the article arriving, a picture loading, the phone unfolding.
  useEffect(() => {
    const box = scroller.current;
    if (!box || !page) return;
    place();
    if (typeof ResizeObserver === "undefined") return;
    const watch = new ResizeObserver(place);
    watch.observe(box);
    for (const child of box.children) watch.observe(child);
    return () => watch.disconnect();
  }, [page]);

  // Opened by a quote's link on a day: the passage it names at the top, flashed; its section's heading where the
  // link names only that, or the words aren't found.
  const land = (view: EditorView) => {
    if (!(section || passage)) return;
    const line = landingLine(view.state.doc.toString(), section, passage);
    if (line !== null) revealLine(view, line);
  };
  // An article already open when another link to it is followed. One opening now lands by its editor's
  // `onReady` below: in development React mounts the editor, throws it away and mounts it again, and an effect
  // here runs once, between the two, on the editor thrown away (the developer, 2026-12-11: "it still link to
  // the top of article").
  useEffect(() => {
    if (page && viewRef.current) land(viewRef.current);
  }, [page, section, passage?.start, passage?.end]);

  /**
   * A passage of the article posted on today as a quote, the article's link under it: its section's
   * when a heading is over the passage (the developer, 2026-12-11: "copy and post the selected text
   * with the link to the section of the article").
   */
  const quote = (text: string, heading: string | null, at?: { x: number; y: number }) => {
    if (!page) return;
    const title = page.meta.title || name;
    const section = heading ? plain(heading) : "";
    onQuote(commentQuote(text, withPassage(section ? articleSectionLink(title, page.meta.url, section) : articleLink(title, page.meta.url), text)), at);
  };

  // A phone has no right-click menu: while words of the article are selected, a chip under them.
  useEffect(() => {
    if (!isPhone || !page) return;
    let hide = 0;
    const look = () => {
      const view = viewRef.current;
      const box = scroller.current;
      const sel = view && box ? selectionIn(view) : null;
      window.clearTimeout(hide);
      if (!sel || !box) {
        hide = window.setTimeout(() => setChip(null), CHIP_STAYS_MS);
        return;
      }
      picked.current = { quote: sel.quote, heading: sel.heading };
      const frame = box.getBoundingClientRect();
      setChip({ top: sel.bottom - frame.top + box.scrollTop + CHIP_BELOW, left: Math.min(Math.max(sel.middle - frame.left, 60), Math.max(60, box.clientWidth - 60)) });
    };
    document.addEventListener("selectionchange", look);
    return () => {
      document.removeEventListener("selectionchange", look);
      window.clearTimeout(hide);
    };
  }, [page]);

  /** The article's link on the clipboard, to paste in a day and ask the agent about it there. */
  const copy = () => {
    if (!page) return;
    copyText(articleLink(page.meta.title || name, page.meta.url)).then(
      () => {
        setCopied(true);
        window.setTimeout(() => setCopied(false), 1500);
      },
      (e) => onError(t("Link not copied: {error}", { error: e instanceof Error ? e.message : String(e) })),
    );
  };

  /** Deletes the article I am looking at (one kept that isn't worth keeping), after asking, and goes back a step. */
  const remove = async () => {
    if (!page || !(await askDelete(page.meta.title || name))) return;
    api.deleteArticle(name).then(refreshKept).then(onBack).catch(fail);
  };

  const waiting = all.filter((a) => !a.read && a.name !== name);
  const next = waiting[0];
  return (
    <>
      <header className={`${COLUMN} flex items-center gap-1 pt-3`}>
        <Back word={back} onBack={onBack} />
        {/* The way up: the list of articles, unless that is what Back goes to. */}
        {!underList && (
          <button data-reader-up className={QUIET} onClick={() => onOpen({ list: true })}>
            <BookOpen size={14} /> {t("Articles")}
          </button>
        )}
        {page && (
          <button data-copy-link className={QUIET} title={t("Copy a link to this article, to paste in a day or a note")} onClick={copy}>
            <Link2 size={14} /> {copied ? t("Link copied") : t("Copy link")}
          </button>
        )}
        {/* Apart from the rest, at the row's end: not pressed by a slip beside Copy link. */}
        {page && (
          <button data-delete-article className={`${QUIET} ml-auto`} title={t("Delete this article from the journal")} onClick={() => void remove()}>
            <Trash2 size={14} /> {t("Delete")}
          </button>
        )}
      </header>
      <div className="relative flex min-h-0 flex-1 flex-col">
      {/* Over the text's right edge, taking no room and no touch: where I am in the article. A computer has its scrollbar. */}
      {isPhone && <div ref={mark} data-place-mark aria-hidden className="pointer-events-none absolute top-0 right-0.5 z-10 w-[3px] rounded-full bg-muted/60" style={{ display: "none" }} />}
      <div
        ref={scroller}
        {...{ [FLOW]: "" }}
        data-reader-scroll
        className={`relative min-h-0 flex-1 overflow-y-auto ${isPhone ? "" : "[scrollbar-gutter:stable_both-edges]"}`}
        onScroll={() => {
          place();
          atEnd();
        }}
      >
        {gone ? (
          <p className={`${COLUMN} pt-10 text-muted`}>{t("This article isn't in the journal.")}</p>
        ) : page ? (
          <>
            <div className={`${COLUMN} pt-6 pb-2`}>
              <h1 data-article-title className="text-[1.7em] leading-tight font-semibold text-fg">
                {page.meta.title || name}
              </h1>
              <Source page={page} onError={onError} />
            </div>
            <Editor
              key={name}
              dark={dark}
              sectionView={sectionView}
              onSectionView={onSectionView}
              date=""
              file={page.file}
              noRefresh={[]}
              cursorAtEnd={false}
              autoFocus={false}
              dayStart={() => 0}
              article={name}
              flow
              frozen
              viewRef={viewRef}
              onChange={() => {}}
              onError={onError}
              onDayLink={onDayLink}
              onFileLink={onFileLink}
              onPostOn={quote}
              onReady={land}
            />
            {/* In the scrolled text, so it moves with the words it is under. The press is kept from the page: it would drop the selection. */}
            {chip && (
              <button
                data-quote-chip
                className="absolute z-10 flex h-8 -translate-x-1/2 items-center gap-1.5 rounded-full border border-line bg-bg px-3 text-sm text-fg shadow-md"
                style={{ top: chip.top, left: chip.left }}
                onPointerDown={(e) => e.preventDefault()}
                onMouseDown={(e) => e.preventDefault()}
                onClick={(e) => {
                  const at = picked.current;
                  // Where the chip was is where the page says it is posted.
                  const box = e.currentTarget.getBoundingClientRect();
                  setChip(null);
                  document.getSelection()?.removeAllRanges();
                  if (at) quote(at.quote, at.heading, { x: (box.left + box.right) / 2, y: box.top });
                }}
              >
                <MessageSquareQuote size={14} /> {t("Post to today")}
              </button>
            )}
            <footer data-article-end className={`${COLUMN} mt-6 mb-24 border-t border-line pt-4 text-sm`}>
              {from.length > 0 && (
                <div data-linked-from className="mb-4">
                  <p className="mb-1 text-muted">{t("Linked from")}</p>
                  <ul>
                    {from.map((f) => (
                      <li key={f.path}>
                        <button className="flex h-7 max-w-full items-center gap-2 rounded-full px-2 text-left hover:bg-hover" onClick={() => onOpenFrom(f.path)}>
                          <span className="grid w-4 shrink-0 place-items-center text-muted">{f.path.startsWith("notes/") ? <FileText size={13} /> : <NotebookPen size={13} />}</span>
                          <span className="truncate text-fg">{f.title}</span>
                        </button>
                      </li>
                    ))}
                  </ul>
                </div>
              )}
              {next && (
                <button data-next className="flex max-w-full items-baseline gap-2 rounded px-2 py-1 text-left hover:bg-hover" onClick={() => onOpen({ article: next.name })}>
                  <span className="shrink-0 text-muted">{t("Next")}</span>
                  <span className="truncate font-medium text-fg">{next.title || next.name}</span>
                  <span className="shrink-0 text-muted">· {minutes(next.minutes)}</span>
                </button>
              )}
              {waiting.length > 1 && (
                <button data-more className={`${QUIET} mt-1`} onClick={() => onOpen({ list: true })}>
                  {t("{n} to read", { n: waiting.length })}
                </button>
              )}
              {!next && (
                <button data-all className={QUIET} onClick={() => onOpen({ list: true })}>
                  <BookOpen size={14} /> {t("All articles")}
                </button>
              )}
            </footer>
          </>
        ) : null}
      </div>
      </div>
    </>
  );
}

function ArticleList({ back, onBack, onOpen, onOpenFrom, onSearch, onError }: LayerProps & { back: string }) {
  const [all, setAll] = useState<Article[] | null>(null);
  const fail = (e: unknown) => onError(isApiError(e) ? e.message : String(e));
  const load = () => api.articles().then(setAll, fail);
  useEffect(() => {
    void load();
    // An article kept while the list is open (my link landed, a sync) comes into it.
    const again = () => void load();
    window.addEventListener(ARTICLES_CHANGED, again);
    return () => window.removeEventListener(ARTICLES_CHANGED, again);
  }, []);
  const mark = (a: Article, read: boolean) => void api.setArticleRead(a.name, read).then(load, fail);
  const remove = async (a: Article) => {
    if (!(await askDelete(a.title || a.name))) return;
    api.deleteArticle(a.name).then(refreshKept).then(load).catch(fail);
  };
  const row = (a: Article) => (
    <li key={a.name} data-article={a.name} className="group flex min-w-0 items-center gap-1 border-b border-line/60 py-2">
      {/* One whose figures couldn't be kept reads better on its page: the row opens the browser, and "saved text" the copy. */}
      <button
        className="min-w-0 flex-1 rounded px-2 py-1 text-left hover:bg-hover"
        title={a.web ? t("Open in browser: {url}", { url: a.url }) : undefined}
        onClick={() => (a.web ? void api.openLink(a.url).catch(fail) : onOpen({ article: a.name }))}
      >
        <span className="flex min-w-0 items-center gap-1.5 font-medium text-fg">
          <span className="truncate">{a.title || a.name}</span>
          {a.web && <SquareArrowOutUpRight size={12} className="shrink-0 text-muted" aria-label={t("Opens in the browser")} />}
        </span>
        <span className="block truncate text-sm text-muted">
          {[a.site, minutes(a.minutes), a.read ? t("read {when}", { when: a.read }) : a.kept ? t("kept {when}", { when: a.kept }) : ""].filter(Boolean).join(" · ")}
        </span>
      </button>
      {a.web && (
        <button data-saved-text className={`${QUIET} shrink-0 text-xs`} title={t("Read the text kept in the journal")} onClick={() => onOpen({ article: a.name })}>
          {t("saved text")}
        </button>
      )}
      {a.from && (
        <button className={`${QUIET} ${isPhone ? "" : "opacity-0 group-hover:opacity-100 focus-visible:opacity-100"}`} title={t("The post it came from")} aria-label={t("The post it came from")} onClick={() => onOpenFrom(a.from!)}>
          <NotebookPen size={14} />
        </button>
      )}
      <button className={`${QUIET} ${isPhone ? "" : "opacity-0 group-hover:opacity-100 focus-visible:opacity-100"}`} title={a.read ? t("Put back to read") : t("Mark as read")} aria-label={a.read ? t("Put back to read") : t("Mark as read")} onClick={() => mark(a, !a.read)}>
        {a.read ? <Undo2 size={14} /> : <Check size={14} />}
      </button>
      <button className={`${QUIET} ${isPhone ? "" : "opacity-0 group-hover:opacity-100 focus-visible:opacity-100"}`} title={t("Delete this article")} aria-label={t("Delete this article")} onClick={() => void remove(a)}>
        <Trash2 size={14} />
      </button>
    </li>
  );
  const waiting = all?.filter((a) => !a.read) ?? [];
  const done = all?.filter((a) => a.read) ?? [];
  return (
    <>
      <header className={`${COLUMN} flex items-center pt-3`}>
        <Back word={back} onBack={onBack} />
        {onSearch && <SearchField small={isPhone} onOpen={onSearch} />}
      </header>
      <div className="min-h-0 flex-1 overflow-y-auto" data-article-list>
        <div className={`${COLUMN} pt-6 pb-24`}>
          <h1 className="flex items-center gap-2 text-[1.7em] leading-tight font-semibold text-fg">{t("Articles")}</h1>
          {all !== null && all.length === 0 && <p className="mt-4 text-muted">{t("No articles yet. A link to a long read posted on a day is kept here to read; “Read here” in a link's menu keeps any other page.")}</p>}
          {waiting.length > 0 && (
            <>
              <h2 className="mt-6 text-sm font-semibold text-muted">{t("To read")}</h2>
              <ul data-to-read>{waiting.map(row)}</ul>
            </>
          )}
          {done.length > 0 && (
            <>
              <h2 className="mt-8 text-sm font-semibold text-muted">{t("Read")}</h2>
              <ul data-read>{done.map(row)}</ul>
            </>
          )}
        </div>
      </div>
    </>
  );
}
