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
  extra: { facts?: Fact[]; genres?: string[]; links?: Link[]; seriesName?: string | null; seriesPosition?: number | null } | null;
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

/** A card in a library grid: a single item or a book series. */
export interface EntryRef { kind: "item" | "series"; id: number; }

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

export interface Settings {
  tmdbKey: string;
  igdbClientId: string;
  igdbClientSecret: string;
  hardcoverToken: string;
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
  tv: { label: "TV Shows", noun: "shows", icon: "📺", provider: "TVMaze", sections: [{ key: "active", label: "Watching" }, { key: "done", label: "Completed" }], doneDateLabel: "Completed on", subtitleHint: "e.g. HBO · 2011–2019" },
  book: { label: "Books", noun: "books", icon: "📚", provider: "Hardcover", sections: [{ key: "active", label: "Reading" }, { key: "todo", label: "To-Read" }, { key: "done", label: "Completed" }], doneDateLabel: "Read on", subtitleHint: "Author(s)" },
  game: { label: "Video Games", noun: "games", icon: "🎮", provider: "IGDB", sections: [{ key: "active", label: "Playing" }, { key: "todo", label: "To-Play" }, { key: "done", label: "Completed" }], doneDateLabel: "Played on", subtitleHint: "e.g. Nintendo · Switch" },
};

export const SERIES_SECTIONS: SectionDef[] = [{ key: "todo", label: "To-Read" }, { key: "active", label: "Reading" }, { key: "done", label: "Read" }];

export function sectionLabel(category: Category, key: Section): string {
  return CATEGORY_META[category].sections.find((s) => s.key === key)?.label ?? key;
}

export const api = {
  appInfo: () => invoke<AppInfo>("app_info"),
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),

  listLibrary: (category: Category) => invoke<LibraryData>("list_library", { category }),
  getItem: (category: Category, id: number) => invoke<Item>("get_item", { category, id }),
  search: (category: Category, query: string) => invoke<SearchResult[]>("search", { category, query }),
  addFromSearch: (category: Category, source: string, externalId: string, section: Section, seriesId: number | null = null) =>
    invoke<Item>("add_from_search", { category, source, externalId, section, seriesId }),
  addManual: (input: ManualInput) => invoke<Item>("add_manual", { input }),
  removeItem: (category: Category, id: number) => invoke<void>("remove_item", { category, id }),
  setSection: (category: Category, id: number, section: Section) =>
    invoke<Item>("set_section", { category, id, section }),
  /** Drop onto `target` to take its slot in `section`; omit the target to go last. */
  moveEntry: (category: Category, dragged: EntryRef, section: Section, target: EntryRef | null) =>
    invoke<void>("move_entry", { category, dragged, section, target }),
  setRating: (category: Category, id: number, rating: number) => invoke<Item>("set_rating", { category, id, rating }),
  refreshItem: (category: Category, id: number) => invoke<Item>("refresh_item", { category, id }),

  // series (books)
  getSeries: (id: number) => invoke<SeriesDetail>("get_series", { id }),
  listSeries: (category: Category) => invoke<SeriesSummary[]>("list_series", { category }),
  createSeries: (category: Category, title: string, itemIds: number[]) =>
    invoke<SeriesSummary>("create_series", { category, title, itemIds }),
  renameSeries: (id: number, title: string) => invoke<SeriesSummary>("rename_series", { id, title }),
  addToSeries: (seriesId: number, itemIds: number[]) => invoke<SeriesSummary>("add_to_series", { seriesId, itemIds }),
  removeFromSeries: (itemId: number) => invoke<Item>("remove_from_series", { itemId }),
  ungroupSeries: (seriesId: number) => invoke<void>("ungroup_series", { seriesId }),
  deleteSeries: (seriesId: number) => invoke<void>("delete_series", { seriesId }),
  setSeriesRead: (seriesId: number, read: boolean) => invoke<SeriesSummary>("set_series_read", { seriesId, read }),
  autoGroupBooks: () => invoke<number>("auto_group_books"),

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
};