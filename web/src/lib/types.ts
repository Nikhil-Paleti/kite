// What kite's API sends, as the app uses it. See the README's App API.

/** One interest an item was filed under, with what the scorer said. */
export interface Filed {
  id: string;
  name: string;
  matched: string[];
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
  /** Where it came from: rss, hn_front, hn_search, hf_papers, youtube_search. */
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

export type View = 'today' | 'interest' | 'hn' | 'research' | 'youtube' | 'saved' | 'all';
