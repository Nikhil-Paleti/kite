// What kite's API sends, as the app uses it. See the README's App API.

/** One interest an item was filed under, with what its analysis said. */
export interface Filed {
  id: string;
  name: string;
  score: number | null;
  summary: string | null;
  why: string | null;
  scored_by: string | null;
  scored_at: number | null;
}

export interface Item {
  id: number;
  url: string;
  link: string;
  title: string;
  text: string;
  author: string;
  thumbnail: string;
  /** Where it came from: rss, hn_front, hn_search, hf_papers, youtube_search, agent. */
  kind: string;
  points: number | null;
  comments_url: string;
  published_at: number | null;
  found_at: number;
  read: boolean;
  saved: boolean;
  hidden: boolean;
  /** 1 thumbs up, -1 thumbs down, 0 neither. */
  feedback: number;
  interests: Filed[];
}

/** New items not analyzed yet, under Today, and why they wait. */
export interface Waiting {
  count: number;
  items: Item[];
  /** none: nothing analyzes; limit: today's analysis is used up; queued: next run takes them. */
  why: 'none' | 'limit' | 'queued';
  daily_items: number;
}

export interface InterestCount {
  id: string;
  name: string;
  unread: number;
}

export interface Counts {
  interests: InterestCount[];
  saved: number;
  open_ideas: number;
}

export type View = 'today' | 'interest' | 'saved' | 'all';

/** An idea for something to do, made from a week of one interest's items. */
export interface Idea {
  id: number;
  interest: { id: string; name: string | null };
  title: string;
  body: string;
  items: { id: number; title: string; link: string }[];
  made_by: string;
  created_at: number;
  dismissed_at: number | null;
}

export type IdeaState = 'open' | 'dismissed';

/** How a background job last went. */
export interface JobRun {
  at: number;
  ok: boolean;
  message: string;
}

/** A place kite reads on a schedule. */
export interface Source {
  id: number;
  kind: string;
  name: string;
  config: Record<string, unknown>;
  /** Feeds every interest that's on, or only `interests`. */
  all_interests: boolean;
  /** The interests it picked, when it doesn't feed them all. */
  interests: string[];
  every_minutes: number;
  enabled: boolean;
  next_at: number;
  /** Failed reads in a row. */
  fails: number;
  last: { at: number | null; ok: boolean | null; message: string };
  /** An agent source that's on and sent nothing for twice its schedule. */
  late: boolean;
}

/** A link added to the Shared source, and whether kite already had it. */
export interface SharedLink {
  item: Item;
  new: boolean;
  /** The Shared source's id. */
  source: number;
  /** How reading the link's page went. */
  page: { ok: boolean; message: string };
}

/** A kind of source kite can read, and what its config takes. */
export interface SourceKind {
  kind: string;
  about: string;
  config: Record<string, string>;
}

export interface SourcesList {
  sources: Source[];
  kinds: SourceKind[];
  youtube_calls_today: number;
}

/** One setting as kite lists it. Secrets say only whether they are set. */
export type Setting = { key: string; about: string } & (
  | { kind: 'text' | 'url'; value: string; default: string }
  | { kind: 'int'; value: number; default: number; min: number; max: number }
  | { kind: 'bool'; value: boolean; default: boolean }
  | { kind: 'choice'; value: string; default: string; options: string[] }
  | { kind: 'secret'; set: boolean }
);

/** How analysis stands: items waiting, held by an analyzer, and done. */
export interface AnalysisStatus {
  waiting: number;
  taken: number;
  analyzed: number;
  /** kite's own analysis through an API. */
  api: { ready: boolean; items_today: number; daily_items: number; last_run: JobRun | null };
}

/** An interest, as you keep it in kite. */
export interface Interest {
  id: string;
  name: string;
  /** Where you ranked it, from 1: the top one counts most. */
  rank: number;
  why: string;
  /** Whether items are analyzed for it, shown in Today and turned into ideas. */
  on: boolean;
}

export interface InterestsStatus {
  interests: Interest[];
}
