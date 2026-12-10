import { invoke } from "@tauri-apps/api/core";

export type Category = "movie" | "tv" | "book" | "game";
export type Section = "todo" | "active" | "done";

export interface Fact { label: string; value: string; }
export interface Link { label: string; url: string; }

export interface TvProgress {
  total: number;
  aired: number;
  watchedAired: number;
  unaired: number;
  seriesEnded: boolean;
  caughtUp: boolean;
  fullyComplete: boolean;
  nextAirdate: string | null;
}

export interface Item {
  id: number;
  category: Category;
  section: Section;
  source: string;
  externalId: string | null;
  title: string;
  subtitle: string | null;
  summary: string | null;
  imageUrl: string | null;
  releaseDate: string | null;
  status: string | null;
  extra: { facts?: Fact[]; genres?: string[]; links?: Link[]; collections?: { key: string; name: string }[]; remakes?: { id: string; name: string; year?: string | null }[]; seriesName?: string | null; seriesPosition?: number | null; releaseLabel?: string | null; releasePrecision?: "day" | "partial" | "tbd" } | null;
  rating: number;
  addedAt: string;
  updatedAt: string;
  lastRefreshed: string | null;
  seriesId: number | null;
  seriesTitle: string | null;
  seriesPosition: number | null;
  /** When the item was watched, read, or played. */
  completedAt: string | null;
  sortOrder: number;
  tv: TvProgress | null;
}

export interface SeriesSummary {
  id: number;
  category: Category;
  title: string;
  section: Section;
  imageUrl: string | null;
  bookCount: number;
  readCount: number;
  authors: string | null;
  createdAt: string;
  sortOrder: number;
}

/** A card in a library grid: a single item or a series. */
export interface EntryRef { kind: "item" | "series"; id: number; }

export interface AddSeriesResult { added: number; inSeries: number; seriesId: number | null; failed: string[]; }

export interface SeriesDetail { series: SeriesSummary; books: Item[]; }
export interface LibraryData { items: Item[]; series: SeriesSummary[]; }

export interface Episode {
  id: number;
  itemId: number;
  externalId: string | null;
  season: number;
  number: number | null;
  name: string | null;
  airdate: string | null;
  airstamp: string | null;
  runtime: number | null;
  summary: string | null;
  imageUrl: string | null;
  watched: boolean;
  watchedAt: string | null;
  aired: boolean;
}

export interface EpisodeWithShow {
  episode: Episode;
  showId: number;
  showTitle: string;
  showImage: string | null;
  remaining: number;
  lastWatchedAt: string | null;
}

export interface SearchResult {
  source: string;
  externalId: string;
  title: string;
  subtitle: string | null;
  summary: string | null;
  imageUrl: string | null;
  year: string | null;
  inLibrary: boolean;
}

export interface Recommendation {
  source: string;
  externalId: string;
  title: string;
  developer: string | null;
  summary: string | null;
  imageUrl: string | null;
  year: string | null;
  genres: string[];
  /** Provider rating out of 100. */
  rating: number | null;
  reason: string;
  /** Full platform names, empty when unknown. */
  platforms: string[];
}

export interface YearRange {
  min: number | null;
  max: number | null;
}

export interface IgnoredGame {
  source: string;
  externalId: string;
  title: string;
  imageUrl: string | null;
  year: string | null;
}

export interface SeenGame {
  source: string;
  externalId: string;
  title: string;
}

export interface DiscoverResult {
  items: Recommendation[];
  /** Unix seconds, 0 when nothing has been generated. */
  generatedAt: number;
  /** Seconds until the list can be rebuilt. */
  refreshIn: number;
  ignoredCount: number;
  /** More picks can be matched in when the list runs low. */
  more: boolean;
}

export interface Settings {
  tmdbKey: string;
  igdbClientId: string;
  igdbClientSecret: string;
  hardcoverToken: string;
  /** IGDB release region key; empty until detected. */
  igdbRegion: string;
  seriesHoverPreview: boolean;
  /** A category key, or "last" for the last viewed category. */
  startupCategory: string;
  ratingPrompt: boolean;
}

/** Provider details for something that is not in the library. */
export interface ItemPreview {
  category: Category;
  source: string;
  externalId: string;
  title: string;
  subtitle: string | null;
  summary: string | null;
  imageUrl: string | null;
  releaseDate: string | null;
  status: string | null;
  extra: Item["extra"];
  /** For shows, every episode, none watched. */
  episodes: Episode[];
}

export interface ManualInput {
  category: Category;
  section: Section;
  title: string;
  subtitle: string | null;
  summary: string | null;
  imageUrl: string | null;
  releaseDate: string | null;
  status: string | null;
  seriesId: number | null;
}

export interface RefreshSummary { refreshed: number; failed: number; errors: string[]; }
export interface AppInfo { dbPath: string; version: string; }

/** One before/after value. Dates are ISO `YYYY-MM-DD`. */
export interface ChangeLine { label: string; from: string | null; to: string | null; }
export interface Stat { label: string; value: string; detail: string | null; }
export interface StatGroup { title: string; stats: Stat[]; }
export interface StatChart { title: string; columns: boolean; bars: { label: string; value: number }[]; }
/** Statistics for one category, or for everything when the category is "all". */
export interface CategoryStats { category: "all" | Category; total: number; groups: StatGroup[]; charts: StatChart[]; }
export interface LibraryStats { categories: CategoryStats[]; }

export interface Change { kind: string; summary: string; lines: ChangeLine[]; }
/** Everything detected for one entry in one refresh. */
export interface HistoryEntry {
  id: number;
  category: Category;
  itemId: number;
  title: string;
  imageUrl: string | null;
  summary: string;
  changes: Change[];
  createdAt: string;
}

export const CATEGORIES: Category[] = ["movie", "tv", "book", "game"];

export interface SectionDef { key: Section; label: string; }

export const CATEGORY_META: Record<
  Category,
  {
    label: string;
    noun: string;
    icon: string;
    provider: string;
    /** In display order. */
    sections: SectionDef[];
    /** Label for the date an item entered its done section. */
    doneDateLabel: string;
    subtitleHint: string;
  }
> = {
  movie: { label: "Movies", noun: "movies", icon: "🎬", provider: "TMDB", sections: [{ key: "active", label: "To-Watch" }, { key: "done", label: "Watched" }], doneDateLabel: "Watched on", subtitleHint: "e.g. 2014 · Christopher Nolan" },
  tv: { label: "TV Shows", noun: "shows", icon: "📺", provider: "TVMaze", sections: [{ key: "active", label: "Watching" }, { key: "todo", label: "To-Watch" }, { key: "done", label: "Completed" }], doneDateLabel: "Completed on", subtitleHint: "e.g. HBO · 2011–2019" },
  book: { label: "Books", noun: "books", icon: "📚", provider: "Hardcover", sections: [{ key: "active", label: "Reading" }, { key: "todo", label: "To-Read" }, { key: "done", label: "Completed" }], doneDateLabel: "Read on", subtitleHint: "Author(s)" },
  game: { label: "Video Games", noun: "games", icon: "🎮", provider: "IGDB", sections: [{ key: "active", label: "Playing" }, { key: "todo", label: "To-Play" }, { key: "done", label: "Played" }], doneDateLabel: "Played on", subtitleHint: "e.g. Nintendo · Switch" },
};

/** Wording for categories whose items can be grouped into series. */
export interface SeriesTerms {
  unit: string;
  sections: SectionDef[];
  done: string;
  notDone: string;
  progress: string;
  allDone: string;
  markDone: string;
  markNotDone: string;
}

const SERIES_TERMS: Partial<Record<Category, SeriesTerms>> = {
  book: {
    unit: "book",
    sections: [{ key: "todo", label: "To-Read" }, { key: "active", label: "Reading" }, { key: "done", label: "Read" }],
    done: "Read", notDone: "Unread", progress: "read", allDone: "All read",
    markDone: "Mark as read", markNotDone: "Mark as unread",
  },
  game: {
    unit: "game",
    sections: [{ key: "todo", label: "To-Play" }, { key: "active", label: "Playing" }, { key: "done", label: "Played" }],
    done: "Played", notDone: "Not played", progress: "played", allDone: "All played",
    markDone: "Mark as played", markNotDone: "Mark as not played",
  },
  tv: {
    unit: "show",
    sections: [{ key: "todo", label: "To-Watch" }, { key: "active", label: "Watching" }, { key: "done", label: "Completed" }],
    done: "Watched", notDone: "Unwatched", progress: "watched", allDone: "All watched",
    markDone: "Mark as watched", markNotDone: "Mark as unwatched",
  },
  movie: {
    unit: "movie",
    sections: [{ key: "active", label: "To-Watch" }, { key: "done", label: "Watched" }],
    done: "Watched", notDone: "Unwatched", progress: "watched", allDone: "All watched",
    markDone: "Mark as watched", markNotDone: "Mark as unwatched",
  },
};

export const hasSeries = (category: Category): boolean => category in SERIES_TERMS;
export const seriesTerms = (category: Category): SeriesTerms => SERIES_TERMS[category] ?? SERIES_TERMS.book!;

export function sectionLabel(category: Category, key: Section): string {
  return CATEGORY_META[category].sections.find((s) => s.key === key)?.label ?? key;
}

export const api = {
  appInfo: () => invoke<AppInfo>("app_info"),
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),

  listLibrary: (category: Category) => invoke<LibraryData>("list_library", { category }),
  getItem: (category: Category, id: number) => invoke<Item>("get_item", { category, id }),
  getTrailer: (category: Category, id: number) => invoke<string | null>("get_trailer", { category, id }),
  previewTrailer: (category: Category, source: string, externalId: string) =>
    invoke<string | null>("preview_trailer", { category, source, externalId }),
  search: (category: Category, query: string) => invoke<SearchResult[]>("search", { category, query }),
  addFromSearch: (category: Category, source: string, externalId: string, section: Section, seriesId: number | null = null) =>
    invoke<Item>("add_from_search", { category, source, externalId, section, seriesId }),
  discover: (category: Category, refresh: boolean) => invoke<DiscoverResult>("discover_items", { category, refresh }),
  markDiscoverSeen: (generation: number, games: SeenGame[]) => invoke<void>("mark_discover_seen", { generation, games }),
  ignoreGame: (game: IgnoredGame) => invoke<void>("ignore_game", { game }),
  unignoreGame: (source: string, externalId: string) => invoke<void>("unignore_game", { source, externalId }),
  listIgnoredGames: (category: Category) => invoke<IgnoredGame[]>("list_ignored_games", { category }),
  getDiscoverYears: (category: Category) => invoke<YearRange>("get_discover_years", { category }),
  setDiscoverYears: (category: Category, range: YearRange) => invoke<void>("set_discover_years", { category, range }),
  getDiscoverPlatforms: () => invoke<string[] | null>("get_discover_platforms"),
  setDiscoverPlatforms: (platforms: string[]) => invoke<void>("set_discover_platforms", { platforms }),
  listPlatforms: () => invoke<string[]>("list_platforms"),
  addManual: (input: ManualInput) => invoke<Item>("add_manual", { input }),
  removeItem: (category: Category, id: number) => invoke<void>("remove_item", { category, id }),
  setSection: (category: Category, id: number, section: Section) =>
    invoke<Item>("set_section", { category, id, section }),
  /** Drop onto `target` to take its slot in `section`; omit the target to go last. */
  moveEntry: (category: Category, dragged: EntryRef, section: Section, target: EntryRef | null) =>
    invoke<void>("move_entry", { category, dragged, section, target }),
  setRating: (category: Category, id: number, rating: number) => invoke<Item>("set_rating", { category, id, rating }),
  setDoneDate: (category: Category, id: number, date: string) => invoke<Item>("set_done_date", { category, id, date }),
  refreshItem: (category: Category, id: number) => invoke<Item>("refresh_item", { category, id }),

  // series (books and games)
  initRegion: (locale: string) => invoke<string>("init_region", { locale }),
  startupCategory: () => invoke<Category>("startup_category"),
  setLastCategory: (category: Category) => invoke<void>("set_last_category", { category }),
  previewDetails: (category: Category, source: string, externalId: string) =>
    invoke<ItemPreview>("preview_details", { category, source, externalId }),
  getSeries: (category: Category, id: number) => invoke<SeriesDetail>("get_series", { category, id }),
  listSeries: (category: Category) => invoke<SeriesSummary[]>("list_series", { category }),
  createSeries: (category: Category, title: string, itemIds: number[]) =>
    invoke<SeriesSummary>("create_series", { category, title, itemIds }),
  renameSeries: (category: Category, id: number, title: string) =>
    invoke<SeriesSummary>("rename_series", { category, id, title }),
  addToSeries: (category: Category, seriesId: number, itemIds: number[]) =>
    invoke<SeriesSummary>("add_to_series", { category, seriesId, itemIds }),
  removeFromSeries: (category: Category, itemId: number) => invoke<Item>("remove_from_series", { category, itemId }),
  ungroupSeries: (category: Category, seriesId: number) => invoke<void>("ungroup_series", { category, seriesId }),
  deleteSeries: (category: Category, seriesId: number) => invoke<void>("delete_series", { category, seriesId }),
  setSeriesRead: (category: Category, seriesId: number, read: boolean) =>
    invoke<SeriesSummary>("set_series_read", { category, seriesId, read }),
  refreshSeries: (category: Category, seriesId: number) =>
    invoke<RefreshSummary>("refresh_series", { category, seriesId }),
  autoGroupSeries: (category: Category) => invoke<number>("auto_group_series", { category }),
  /** Every entry of a provider collection such as "igdb:123" or "tmdb:456", flagged when already in the library. */
  seriesGames: (category: Category, collectionKey: string) =>
    invoke<SearchResult[]>("series_games", { category, collectionKey }),
  addCollectionAsSeries: (category: Category, collectionKey: string, collectionName: string, externalIds: string[], section: Section) =>
    invoke<AddSeriesResult>("add_collection_as_series", { category, collectionKey, collectionName, externalIds, section }),

  // tv
  getEpisodes: (itemId: number) => invoke<Episode[]>("get_episodes", { itemId }),
  setEpisodeWatched: (episodeId: number, watched: boolean) => invoke<Item>("set_episode_watched", { episodeId, watched }),
  setSeasonWatched: (itemId: number, season: number, watched: boolean) =>
    invoke<Item>("set_season_watched", { itemId, season, watched }),
  markAllWatched: (itemId: number) => invoke<Item>("mark_all_watched", { itemId }),
  addManualEpisodes: (itemId: number, season: number, count: number) =>
    invoke<void>("add_manual_episodes", { itemId, season, count }),
  watchNext: () => invoke<EpisodeWithShow[]>("watch_next"),
  upcoming: () => invoke<EpisodeWithShow[]>("upcoming"),
  refreshAllTv: (staleHours: number | null) => invoke<RefreshSummary>("refresh_all_tv", { staleHours }),

  // history
  getStats: () => invoke<LibraryStats>("get_stats"),
  listHistory: () => invoke<HistoryEntry[]>("list_history"),
  getHistoryEntry: (id: number) => invoke<HistoryEntry>("get_history_entry", { id }),
  clearHistory: () => invoke<void>("clear_history"),
};

export const HISTORY_ADDED_EVENT = "history-added";
