//! Library statistics, computed from the stored items and episodes.

use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, Duration, NaiveDate};
use serde::Serialize;
use serde_json::Value;

use crate::models::{Episode, Item};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Stat {
    pub label: String,
    pub value: String,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StatGroup {
    pub title: String,
    pub stats: Vec<Stat>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Bar {
    pub label: String,
    pub value: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Chart {
    pub title: String,
    /// True for a time or scale axis that reads left to right as columns.
    pub columns: bool,
    pub bars: Vec<Bar>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryStats {
    pub category: String,
    pub total: usize,
    pub groups: Vec<StatGroup>,
    pub charts: Vec<Chart>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Stats {
    pub categories: Vec<CategoryStats>,
}

/// Wording that differs per category.
struct Words {
    done_verb: &'static str,
    sections: &'static [(&'static str, &'static str)],
}

fn words(category: &str) -> Words {
    match category {
        "movie" => Words { done_verb: "Watched", sections: &[("active", "To-Watch"), ("done", "Watched")] },
        "tv" => Words { done_verb: "Completed", sections: &[("active", "Watching"), ("todo", "To-Watch"), ("done", "Completed")] },
        "book" => Words { done_verb: "Read", sections: &[("active", "Reading"), ("todo", "To-Read"), ("done", "Read")] },
        _ => Words { done_verb: "Played", sections: &[("active", "Playing"), ("todo", "To-Play"), ("done", "Played")] },
    }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

// ------------------------------------------------------------------ helpers

fn stat(label: &str, value: impl Into<String>, detail: Option<String>) -> Stat {
    Stat { label: label.to_string(), value: value.into(), detail }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn fact<'a>(it: &'a Item, label: &str) -> Option<&'a str> {
    it.extra["facts"].as_array()?.iter().find(|f| f["label"] == label)?["value"].as_str()
}

fn fact_list(it: &Item, label: &str) -> Vec<String> {
    fact(it, label)
        .map(|v| v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect())
        .unwrap_or_default()
}

fn genres(it: &Item) -> Vec<String> {
    it.extra["genres"]
        .as_array()
        .map(|a| a.iter().filter_map(|g| g.as_str().map(String::from)).collect())
        .unwrap_or_default()
}

/// "142 min" or "2h 22m" as minutes.
fn minutes(s: &str) -> Option<i64> {
    let s = s.trim();
    if let Some((h, rest)) = s.split_once('h') {
        let h: i64 = h.trim().parse().ok()?;
        let m: i64 = rest.trim().trim_end_matches('m').trim().parse().unwrap_or(0);
        Some(h * 60 + m)
    } else {
        s.trim_end_matches("min").trim().parse().ok()
    }
}

/// The provider's public rating on a 10 point scale, from a fact such as "7.8 / 10".
fn public_rating(it: &Item) -> Option<f64> {
    for label in ["TMDB score", "TVMaze rating", "Hardcover rating", "IGDB rating"] {
        if let Some(v) = fact(it, label) {
            let (a, b) = v.split_once('/')?;
            let (a, b): (f64, f64) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
            if b > 0.0 {
                return Some(a / b * 10.0);
            }
        }
    }
    None
}

fn date_of(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok()
}

fn completed(it: &Item) -> Option<NaiveDate> {
    it.completed_at.as_deref().and_then(date_of)
}

fn added(it: &Item) -> Option<NaiveDate> {
    date_of(&it.added_at)
}

fn release_year(it: &Item) -> Option<i32> {
    it.release_date.as_deref()?.get(..4)?.parse().ok()
}

fn month_key(d: NaiveDate) -> (i32, u32) {
    (d.year(), d.month())
}

/// The last twelve months ending with today's, oldest first.
fn last_months(today: NaiveDate) -> Vec<(i32, u32)> {
    let mut out = Vec::new();
    let (mut y, mut m) = month_key(today);
    for _ in 0..12 {
        out.push((y, m));
        if m == 1 {
            y -= 1;
            m = 12;
        } else {
            m -= 1;
        }
    }
    out.reverse();
    out
}

fn month_label((y, m): (i32, u32)) -> String {
    format!("{} {:02}", MONTHS[(m - 1) as usize], y.rem_euclid(100))
}

fn monthly_chart(title: &str, dates: &[NaiveDate], today: NaiveDate) -> Chart {
    let mut counts: HashMap<(i32, u32), usize> = HashMap::new();
    for d in dates {
        *counts.entry(month_key(*d)).or_default() += 1;
    }
    Chart {
        title: title.to_string(),
        columns: true,
        bars: last_months(today)
            .into_iter()
            .map(|k| Bar { label: month_label(k), value: counts.get(&k).copied().unwrap_or(0) as f64 })
            .collect(),
    }
}

fn mean(v: &[f64]) -> Option<f64> {
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}

fn fmt1(x: f64) -> String {
    format!("{x:.1}")
}

fn duration(min: i64) -> String {
    if min < 60 {
        format!("{min} min")
    } else if min < 48 * 60 {
        format!("{} hr {} min", min / 60, min % 60)
    } else {
        format!("{} days {} hr", min / 1440, (min % 1440) / 60)
    }
}

fn join_titles(titles: &[&str]) -> String {
    let shown: Vec<&str> = titles.iter().take(3).copied().collect();
    let mut s = shown.join(", ");
    if titles.len() > shown.len() {
        s.push_str(&format!(" and {} more", titles.len() - shown.len()));
    }
    s
}

/// Keys by how many times they occur, most first, ties alphabetical.
fn top_counts(keys: impl Iterator<Item = String>) -> Vec<(String, usize)> {
    let mut map: HashMap<String, usize> = HashMap::new();
    for k in keys {
        *map.entry(k).or_default() += 1;
    }
    let mut v: Vec<_> = map.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v
}

fn bars_of(counts: &[(String, usize)], n: usize) -> Vec<Bar> {
    counts.iter().take(n).map(|(k, c)| Bar { label: k.clone(), value: *c as f64 }).collect()
}

/// The key whose ratings average highest (or lowest) among keys with at least `min` ratings.
fn best_average(groups: &HashMap<String, Vec<f64>>, min: usize, highest: bool) -> Option<(String, f64, usize)> {
    let mut c: Vec<(String, f64, usize)> = groups
        .iter()
        .filter(|(_, v)| v.len() >= min)
        .filter_map(|(k, v)| mean(v).map(|a| (k.clone(), a, v.len())))
        .collect();
    c.sort_by(|a, b| {
        let o = a.1.total_cmp(&b.1).then(a.2.cmp(&b.2)).then_with(|| b.0.cmp(&a.0));
        if highest { o.reverse() } else { o }
    });
    c.into_iter().next()
}

/// Ratings collected under each key an item has.
fn ratings_by<F: Fn(&Item) -> Vec<String>>(items: &[&Item], keys: F) -> HashMap<String, Vec<f64>> {
    let mut map: HashMap<String, Vec<f64>> = HashMap::new();
    for it in items.iter().filter(|i| i.rating > 0) {
        for k in keys(it) {
            map.entry(k).or_default().push(it.rating as f64);
        }
    }
    map
}

fn push_group(groups: &mut Vec<StatGroup>, title: &str, stats: Vec<Option<Stat>>) {
    let stats: Vec<Stat> = stats.into_iter().flatten().collect();
    if !stats.is_empty() {
        groups.push(StatGroup { title: title.to_string(), stats });
    }
}

fn top_titles(items: &[&Item], highest: bool) -> Option<Stat> {
    let rated: Vec<&&Item> = items.iter().filter(|i| i.rating > 0).collect();
    let target = if highest { rated.iter().map(|i| i.rating).max()? } else { rated.iter().map(|i| i.rating).min()? };
    let titles: Vec<&str> = rated.iter().filter(|i| i.rating == target).map(|i| i.title.as_str()).collect();
    Some(stat(
        if highest { "Highest rated" } else { "Lowest rated" },
        join_titles(&titles),
        Some(format!("{target} / 10")),
    ))
}

// ------------------------------------------------------------------- common

fn common(category: &str, items: &[&Item], today: NaiveDate) -> (Vec<StatGroup>, Vec<Chart>) {
    let w = words(category);
    let mut groups = Vec::new();
    let mut charts = Vec::new();
    let total = items.len();
    let finished: Vec<&Item> = items.iter().copied().filter(|i| i.section == "done").collect();
    let pct = |n: usize, d: usize| if d == 0 { 0 } else { (n * 100 + d / 2) / d };

    // Library
    let thirty = today - Duration::days(30);
    let added_this_year = items.iter().filter(|i| added(i).map_or(false, |d| d.year() == today.year())).count();
    let added_recent = items.iter().filter(|i| added(i).map_or(false, |d| d >= thirty && d <= today)).count();
    let done_this_year = finished.iter().filter(|i| completed(i).map_or(false, |d| d.year() == today.year())).count();
    let done_recent = finished.iter().filter(|i| completed(i).map_or(false, |d| d >= thirty && d <= today)).count();
    let oldest = items.iter().filter_map(|i| added(i).map(|d| (d, *i))).min_by_key(|(d, i)| (*d, i.id));
    let latest = finished.iter().filter_map(|i| completed(i).map(|d| (d, *i))).max_by_key(|(d, i)| (*d, i.id));
    let busiest = top_counts(finished.iter().filter_map(|i| completed(i)).map(|d| month_label(month_key(d)))).into_iter().next();
    let days_to_finish: Vec<f64> = finished
        .iter()
        .filter_map(|i| Some((completed(i)? - added(i)?).num_days()))
        .filter(|d| *d >= 0)
        .map(|d| d as f64)
        .collect();
    let mut lib = vec![Some(stat("In library", total.to_string(), None))];
    for (key, label) in w.sections {
        let n = items.iter().filter(|i| i.section == *key).count();
        lib.push(Some(stat(label, n.to_string(), Some(format!("{}% of library", pct(n, total))))));
    }
    lib.push(Some(stat(&format!("Added in {}", today.year()), added_this_year.to_string(), None)));
    lib.push(Some(stat("Added in the last 30 days", added_recent.to_string(), None)));
    lib.push(Some(stat(&format!("{} in {}", w.done_verb, today.year()), done_this_year.to_string(), None)));
    lib.push(Some(stat(&format!("{} in the last 30 days", w.done_verb), done_recent.to_string(), None)));
    lib.push(oldest.map(|(d, i)| stat("Longest in library", i.title.clone(), Some(format!("added {d}")))));
    lib.push(latest.map(|(d, i)| stat(&format!("Most recently {}", w.done_verb.to_lowercase()), i.title.clone(), Some(d.to_string()))));
    lib.push(busiest.map(|(m, n)| stat("Busiest month", m, Some(plural(n, "finish", "finishes")))));
    lib.push((days_to_finish.len() >= 3).then(|| {
        stat(
            "Average time from adding to finishing",
            format!("{:.0} days", mean(&days_to_finish).unwrap_or(0.0)),
            Some(format!("across {} items", days_to_finish.len())),
        )
    }));
    push_group(&mut groups, "Library", lib);

    // Ratings
    let rated: Vec<&Item> = items.iter().copied().filter(|i| i.rating > 0).collect();
    let values: Vec<f64> = rated.iter().map(|i| i.rating as f64).collect();
    let mut sorted = values.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let median = (!sorted.is_empty()).then(|| {
        let n = sorted.len();
        if n % 2 == 1 { sorted[n / 2] } else { (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0 }
    });
    let common_rating = top_counts(rated.iter().map(|i| i.rating.to_string())).into_iter().next();
    let mut rat = vec![
        Some(stat("Rated", rated.len().to_string(), Some(format!("{}% of library", pct(rated.len(), total))))),
        mean(&values).map(|a| stat("Average rating", fmt1(a), Some(format!("{} ratings", rated.len())))),
        median.map(|m| stat("Median rating", fmt1(m), None)),
        common_rating.map(|(r, n)| stat("Most common rating", r, Some(plural(n, "title", "titles")))),
        top_titles(&rated, true),
        top_titles(&rated, false),
    ];
    if !rated.is_empty() {
        rat.push(Some(stat("Rated 9 or 10", rated.iter().filter(|i| i.rating >= 9).count().to_string(), None)));
        rat.push(Some(stat("Rated 5 or below", rated.iter().filter(|i| i.rating <= 5).count().to_string(), None)));
    }
    let unrated_done = finished.iter().filter(|i| i.rating == 0).count();
    rat.push((!finished.is_empty()).then(|| stat(&format!("{} but not rated", w.done_verb), unrated_done.to_string(), None)));
    push_group(&mut groups, "Ratings", rat);

    // Public score comparison
    let both: Vec<(&Item, f64)> = rated.iter().filter_map(|i| Some((*i, public_rating(i)?))).collect();
    if both.len() >= 3 {
        let mine = mean(&both.iter().map(|(i, _)| i.rating as f64).collect::<Vec<_>>()).unwrap_or(0.0);
        let public = mean(&both.iter().map(|(_, p)| *p).collect::<Vec<_>>()).unwrap_or(0.0);
        let diff = mine - public;
        let gap = |highest: bool| {
            both.iter()
                .filter(|(i, p)| (i.rating as f64 - p > 0.0) == highest && (i.rating as f64 - p) != 0.0)
                .max_by(|a, b| (a.0.rating as f64 - a.1).abs().total_cmp(&(b.0.rating as f64 - b.1).abs()).then_with(|| b.0.title.cmp(&a.0.title)))
        };
        push_group(
            &mut groups,
            "You versus the public",
            vec![
                Some(stat("Your average on these titles", fmt1(mine), Some(format!("{} titles with a public score", both.len())))),
                Some(stat("Public average on the same titles", fmt1(public), None)),
                Some(stat(
                    "You rate",
                    if diff.abs() < 0.05 { "in line with the public".to_string() } else if diff > 0.0 { format!("{} points higher", fmt1(diff)) } else { format!("{} points lower", fmt1(-diff)) },
                    None,
                )),
                gap(true).map(|(i, p)| stat("Loved more than the public", i.title.clone(), Some(format!("you {} / 10, public {}", i.rating, fmt1(*p))))),
                gap(false).map(|(i, p)| stat("Liked less than the public", i.title.clone(), Some(format!("you {} / 10, public {}", i.rating, fmt1(*p))))),
            ],
        );
    }

    // Genres
    let genre_counts = top_counts(items.iter().flat_map(|i| genres(i)));
    let by_genre = ratings_by(items, genres);
    let fav = |highest: bool, label: &str| {
        best_average(&by_genre, 2, highest).map(|(g, a, n)| stat(label, g, Some(format!("{} average across {n} rated", fmt1(a)))))
    };
    push_group(
        &mut groups,
        "Genres",
        vec![
            genre_counts.first().map(|(g, n)| stat("Most common genre", g.clone(), Some(plural(*n, "title", "titles")))),
            fav(true, "Highest-rated genre"),
            fav(false, "Lowest-rated genre"),
            (!genre_counts.is_empty()).then(|| stat("Different genres", genre_counts.len().to_string(), None)),
        ],
    );

    // Release dates
    let dated: Vec<(i32, &Item)> = items.iter().filter_map(|i| Some((release_year(i)?, *i))).collect();
    let decade = |i: &Item| release_year(i).map(|y| format!("{}s", y / 10 * 10)).into_iter().collect::<Vec<_>>();
    let decades = top_counts(items.iter().flat_map(|i| decade(i)));
    let by_decade = ratings_by(items, decade);
    let years: Vec<f64> = dated.iter().map(|(y, _)| *y as f64).collect();
    push_group(
        &mut groups,
        "Release dates",
        vec![
            dated.iter().min_by_key(|(y, i)| (*y, i.id)).map(|(y, i)| stat("Oldest release", i.title.clone(), Some(y.to_string()))),
            dated.iter().max_by_key(|(y, i)| (*y, i.id)).map(|(y, i)| stat("Newest release", i.title.clone(), Some(y.to_string()))),
            decades.first().map(|(d, n)| stat("Most common decade", d.clone(), Some(plural(*n, "title", "titles")))),
            best_average(&by_decade, 2, true).map(|(d, a, n)| stat("Highest-rated decade", d, Some(format!("{} average across {n} rated", fmt1(a))))),
            mean(&years).map(|y| stat("Average release year", format!("{y:.0}"), None)),
        ],
    );

    // Series
    if category == "book" || category == "game" {
        let mut by_series: BTreeMap<String, Vec<&Item>> = BTreeMap::new();
        for i in items {
            if let Some(t) = i.series_title.as_ref().filter(|t| !t.is_empty()) {
                by_series.entry(t.clone()).or_default().push(*i);
            }
        }
        let standalone = items.iter().filter(|i| i.series_title.as_deref().map_or(true, str::is_empty)).count();
        let largest = by_series.iter().max_by(|a, b| a.1.len().cmp(&b.1.len()).then_with(|| b.0.cmp(a.0)));
        let most_done = by_series
            .iter()
            .map(|(t, v)| (t, v.iter().filter(|i| i.section == "done").count(), v.len()))
            .filter(|(_, d, _)| *d > 0)
            .max_by(|a, b| a.1.cmp(&b.1).then(a.2.cmp(&b.2)).then_with(|| b.0.cmp(a.0)));
        let series_ratings: HashMap<String, Vec<f64>> = by_series
            .iter()
            .map(|(t, v)| (t.clone(), v.iter().filter(|i| i.rating > 0).map(|i| i.rating as f64).collect()))
            .collect();
        let noun = if category == "book" { "books" } else { "games" };
        push_group(
            &mut groups,
            "Series",
            vec![
                (!by_series.is_empty()).then(|| stat("Series", by_series.len().to_string(), Some(format!("{standalone} standalone {noun}")))),
                largest.map(|(t, v)| stat("Largest series", t.clone(), Some(format!("{} {noun}", v.len())))),
                most_done.map(|(t, d, n)| {
                    stat(
                        &format!("Most {} series", w.done_verb.to_lowercase()),
                        t.clone(),
                        Some(format!("{d} of {n} {}", w.done_verb.to_lowercase())),
                    )
                }),
                best_average(&series_ratings, 2, true).map(|(t, a, n)| stat("Highest-rated series", t, Some(format!("{} average across {n} rated", fmt1(a))))),
            ],
        );
    }

    // Charts
    charts.push(Chart {
        title: "Ratings".into(),
        columns: true,
        bars: (1..=10)
            .map(|r| Bar { label: r.to_string(), value: rated.iter().filter(|i| i.rating == r).count() as f64 })
            .collect(),
    });
    let finish_dates: Vec<NaiveDate> = finished.iter().filter_map(|i| completed(i)).collect();
    charts.push(monthly_chart(&format!("{} per month", w.done_verb), &finish_dates, today));
    if !genre_counts.is_empty() {
        charts.push(Chart { title: "Top genres".into(), columns: false, bars: bars_of(&genre_counts, 8) });
    }
    let mut dec: Vec<(String, usize)> = decades;
    dec.sort_by(|a, b| a.0.cmp(&b.0));
    if !dec.is_empty() {
        charts.push(Chart { title: "By release decade".into(), columns: false, bars: bars_of(&dec, dec.len()) });
    }
    (groups, charts)
}

fn bucket_chart(title: &str, values: &[i64], edges: &[(i64, &str)]) -> Option<Chart> {
    if values.is_empty() {
        return None;
    }
    let mut counts = vec![0usize; edges.len()];
    for v in values {
        let idx = edges.iter().rposition(|(from, _)| v >= from).unwrap_or(0);
        counts[idx] += 1;
    }
    Some(Chart {
        title: title.to_string(),
        columns: false,
        bars: edges.iter().zip(counts).map(|((_, l), c)| Bar { label: l.to_string(), value: c as f64 }).collect(),
    })
}

fn extremes(items: &[(&Item, i64)], unit: &str, longest_label: &str, shortest_label: &str) -> Vec<Option<Stat>> {
    vec![
        items
            .iter()
            .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.title.cmp(&a.0.title)))
            .map(|(i, v)| stat(longest_label, i.title.clone(), Some(format!("{v} {unit}")))),
        items
            .iter()
            .min_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.title.cmp(&b.0.title)))
            .map(|(i, v)| stat(shortest_label, i.title.clone(), Some(format!("{v} {unit}")))),
    ]
}

// ----------------------------------------------------------------- movies

fn movies(items: &[&Item], today: NaiveDate) -> CategoryStats {
    let (mut groups, mut charts) = common("movie", items, today);
    let done: Vec<&Item> = items.iter().copied().filter(|i| i.section == "done").collect();
    let runtime = |i: &Item| fact(i, "Runtime").and_then(minutes);
    let done_times: Vec<(&Item, i64)> = done.iter().filter_map(|i| Some((*i, runtime(i)?))).collect();
    let all_times: Vec<i64> = items.iter().filter_map(|i| runtime(i)).collect();
    let total: i64 = done_times.iter().map(|(_, m)| m).sum();
    let year_total: i64 = done_times
        .iter()
        .filter(|(i, _)| completed(i).map_or(false, |d| d.year() == today.year()))
        .map(|(_, m)| m)
        .sum();
    let backlog: i64 = items.iter().filter(|i| i.section == "active").filter_map(|i| runtime(i)).sum();
    let cast = top_counts(done.iter().flat_map(|i| fact_list(i, "Starring")));
    let cast_ratings = ratings_by(items, |i| fact_list(i, "Starring"));
    let mut watch = vec![
        (!done_times.is_empty()).then(|| stat("Total time watched", duration(total), Some(plural(done_times.len(), "movie", "movies")))),
        (year_total > 0).then(|| stat(&format!("Time watched in {}", today.year()), duration(year_total), None)),
        mean(&all_times.iter().map(|m| *m as f64).collect::<Vec<_>>()).map(|a| stat("Average runtime", duration(a.round() as i64), None)),
        (backlog > 0).then(|| stat("To-Watch runtime", duration(backlog), Some("still ahead of you".into()))),
    ];
    watch.extend(extremes(&done_times, "min", "Longest movie watched", "Shortest movie watched"));
    push_group(&mut groups, "Watching", watch);
    push_group(
        &mut groups,
        "Cast",
        vec![
            cast.first().map(|(n, c)| stat("Most-watched cast member", n.clone(), Some(plural(*c, "movie", "movies")))),
            cast.get(1).map(|(n, c)| stat("Runner-up", n.clone(), Some(plural(*c, "movie", "movies")))),
            best_average(&cast_ratings, 2, true).map(|(n, a, c)| stat("Highest-rated cast member", n, Some(format!("{} average across {c} rated", fmt1(a))))),
        ],
    );
    let minutes_done: Vec<i64> = done_times.iter().map(|(_, m)| *m).collect();
    if let Some(c) = bucket_chart(
        "Watched movies by length",
        &minutes_done,
        &[(0, "Under 90 min"), (90, "90 to 119"), (120, "120 to 149"), (150, "150 or more")],
    ) {
        charts.push(c);
    }
    CategoryStats { category: "movie".into(), total: items.len(), groups, charts }
}

// --------------------------------------------------------------------- tv

fn tv(items: &[&Item], eps: &HashMap<i64, Vec<Episode>>, today: NaiveDate) -> CategoryStats {
    let (mut groups, mut charts) = common("tv", items, today);
    let show_minutes = |i: &Item| fact(i, "Runtime").and_then(minutes).unwrap_or(0);
    let ep_minutes = |i: &Item, e: &Episode| e.runtime.filter(|r| *r > 0).unwrap_or_else(|| show_minutes(i));
    let thirty = today - Duration::days(30);

    let mut watched_total = 0usize;
    let mut watched_minutes = 0i64;
    let mut backlog = 0usize;
    let mut backlog_minutes = 0i64;
    let mut this_year = 0usize;
    let mut recent = 0usize;
    let mut watched_dates = Vec::new();
    let mut per_show: Vec<(&Item, usize, usize, i64)> = Vec::new();
    for it in items {
        let list = eps.get(&it.id).map(Vec::as_slice).unwrap_or(&[]);
        let mut w = 0;
        for e in list {
            if e.watched {
                w += 1;
                watched_minutes += ep_minutes(it, e);
                if let Some(d) = e.watched_at.as_deref().and_then(date_of) {
                    watched_dates.push(d);
                    if d.year() == today.year() {
                        this_year += 1;
                    }
                    if d >= thirty && d <= today {
                        recent += 1;
                    }
                }
            } else if e.aired {
                backlog += 1;
                backlog_minutes += ep_minutes(it, e);
            }
        }
        watched_total += w;
        let seasons = list.iter().map(|e| e.season).max().unwrap_or(0);
        per_show.push((*it, w, list.len(), seasons));
    }

    let most_watched = per_show.iter().filter(|s| s.1 > 0).max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.title.cmp(&a.0.title)));
    let longest = per_show.iter().filter(|s| s.2 > 0).max_by(|a, b| a.2.cmp(&b.2).then_with(|| b.0.title.cmp(&a.0.title)));
    let most_seasons = per_show.iter().filter(|s| s.3 > 0).max_by(|a, b| a.3.cmp(&b.3).then_with(|| b.0.title.cmp(&a.0.title)));
    let started = per_show.iter().filter(|s| s.1 > 0).count();
    let with_eps: Vec<f64> = per_show.iter().filter(|s| s.2 > 0).map(|s| s.2 as f64).collect();
    let caught_up = items.iter().filter(|i| i.tv.as_ref().map_or(false, |t| t.caught_up)).count();
    let fully = items.iter().filter(|i| i.tv.as_ref().map_or(false, |t| t.fully_complete)).count();
    let ended = items.iter().filter(|i| i.status.as_deref().map_or(false, |s| s.eq_ignore_ascii_case("ended"))).count();
    let running = items.iter().filter(|i| i.status.as_deref().map_or(false, |s| s.eq_ignore_ascii_case("running"))).count();

    push_group(
        &mut groups,
        "Episodes",
        vec![
            Some(stat("Episodes watched", watched_total.to_string(), Some(plural(started, "show started", "shows started")))),
            (watched_minutes > 0).then(|| stat("Time spent watching", duration(watched_minutes), None)),
            Some(stat(&format!("Episodes watched in {}", today.year()), this_year.to_string(), None)),
            Some(stat("Episodes watched in the last 30 days", recent.to_string(), None)),
            most_watched.map(|s| stat("Most episodes of a show watched", s.0.title.clone(), Some(format!("{} episodes", s.1)))),
            longest.map(|s| stat("Longest show", s.0.title.clone(), Some(format!("{} episodes", s.2)))),
            most_seasons.map(|s| stat("Most seasons", s.0.title.clone(), Some(plural(s.3 as usize, "season", "seasons")))),
            mean(&with_eps).map(|a| stat("Average episodes per show", format!("{a:.0}"), None)),
            (backlog > 0).then(|| stat("Aired but unwatched", backlog.to_string(), Some(format!("about {} to catch up", duration(backlog_minutes))))),
        ],
    );
    push_group(
        &mut groups,
        "Shows",
        vec![
            Some(stat("Caught up", caught_up.to_string(), Some("watched everything that has aired".into()))),
            Some(stat("Fully complete", fully.to_string(), Some("ended and fully watched".into()))),
            (running > 0).then(|| stat("Still running", running.to_string(), None)),
            (ended > 0).then(|| stat("Ended", ended.to_string(), None)),
        ],
    );
    let networks = top_counts(items.iter().filter_map(|i| fact(i, "Network").map(String::from)));
    let by_network = ratings_by(items, |i| fact(i, "Network").map(String::from).into_iter().collect());
    push_group(
        &mut groups,
        "Networks",
        vec![
            networks.first().map(|(n, c)| stat("Most common network", n.clone(), Some(plural(*c, "show", "shows")))),
            best_average(&by_network, 2, true).map(|(n, a, c)| stat("Highest-rated network", n, Some(format!("{} average across {c} rated", fmt1(a))))),
            (!networks.is_empty()).then(|| stat("Different networks", networks.len().to_string(), None)),
        ],
    );
    charts.push(monthly_chart("Episodes watched per month", &watched_dates, today));
    if !networks.is_empty() {
        charts.push(Chart { title: "Top networks".into(), columns: false, bars: bars_of(&networks, 8) });
    }
    let mut top: Vec<&(&Item, usize, usize, i64)> = per_show.iter().filter(|s| s.1 > 0).collect();
    top.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.title.cmp(&b.0.title)));
    if !top.is_empty() {
        charts.push(Chart {
            title: "Most episodes watched".into(),
            columns: false,
            bars: top.iter().take(8).map(|s| Bar { label: s.0.title.clone(), value: s.1 as f64 }).collect(),
        });
    }
    CategoryStats { category: "tv".into(), total: items.len(), groups, charts }
}

// ------------------------------------------------------------------ books

fn authors(it: &Item) -> Vec<String> {
    it.subtitle
        .as_deref()
        .map(|s| s.split(',').map(|a| a.trim().to_string()).filter(|a| !a.is_empty()).collect())
        .unwrap_or_default()
}

fn books(items: &[&Item], today: NaiveDate) -> CategoryStats {
    let (mut groups, mut charts) = common("book", items, today);
    let done: Vec<&Item> = items.iter().copied().filter(|i| i.section == "done").collect();
    let pages = |i: &Item| fact(i, "Pages").and_then(|p| p.trim().parse::<i64>().ok());
    let done_pages: Vec<(&Item, i64)> = done.iter().filter_map(|i| Some((*i, pages(i)?))).collect();
    let all_pages: Vec<f64> = items.iter().filter_map(|i| pages(i)).map(|p| p as f64).collect();
    let total: i64 = done_pages.iter().map(|(_, p)| p).sum();
    let year_pages: i64 = done_pages
        .iter()
        .filter(|(i, _)| completed(i).map_or(false, |d| d.year() == today.year()))
        .map(|(_, p)| p)
        .sum();
    let backlog: i64 = items.iter().filter(|i| i.section != "done").filter_map(|i| pages(i)).sum();
    let recent_months = last_months(today);
    let last_year = done
        .iter()
        .filter_map(|i| completed(i))
        .filter(|d| recent_months.contains(&month_key(*d)))
        .count();

    let mut reading = vec![
        (!done_pages.is_empty()).then(|| stat("Pages read", total.to_string(), Some(plural(done_pages.len(), "book", "books")))),
        (year_pages > 0).then(|| stat(&format!("Pages read in {}", today.year()), year_pages.to_string(), None)),
        mean(&all_pages).map(|a| stat("Average book length", format!("{a:.0} pages"), None)),
        (last_year > 0).then(|| stat("Books per month", format!("{:.1}", last_year as f64 / 12.0), Some("over the last 12 months".into()))),
        (backlog > 0).then(|| stat("Pages still to read", backlog.to_string(), Some("across unfinished books".into()))),
    ];
    reading.extend(extremes(&done_pages, "pages", "Longest book read", "Shortest book read"));
    push_group(&mut groups, "Reading", reading);

    let author_counts = top_counts(done.iter().flat_map(|i| authors(i)));
    let all_authors = top_counts(items.iter().flat_map(|i| authors(i)));
    let by_author = ratings_by(items, authors);
    push_group(
        &mut groups,
        "Authors",
        vec![
            author_counts.first().map(|(a, n)| stat("Most-read author", a.clone(), Some(plural(*n, "book", "books")))),
            author_counts.get(1).map(|(a, n)| stat("Runner-up", a.clone(), Some(plural(*n, "book", "books")))),
            best_average(&by_author, 2, true).map(|(a, avg, n)| stat("Highest-rated author", a, Some(format!("{} average across {n} rated", fmt1(avg))))),
            (!all_authors.is_empty()).then(|| stat("Different authors", all_authors.len().to_string(), None)),
        ],
    );
    let page_values: Vec<i64> = done_pages.iter().map(|(_, p)| *p).collect();
    if let Some(c) = bucket_chart(
        "Books read by length",
        &page_values,
        &[(0, "Under 200"), (200, "200 to 349"), (350, "350 to 499"), (500, "500 or more")],
    ) {
        charts.push(c);
    }
    if !author_counts.is_empty() {
        charts.push(Chart { title: "Most-read authors".into(), columns: false, bars: bars_of(&author_counts, 8) });
    }
    CategoryStats { category: "book".into(), total: items.len(), groups, charts }
}

// ------------------------------------------------------------------ games

fn games(items: &[&Item], today: NaiveDate) -> CategoryStats {
    let (mut groups, mut charts) = common("game", items, today);
    let total = items.len();
    let count = |s: &str| items.iter().filter(|i| i.section == s).count();
    let (done, active, todo) = (count("done"), count("active"), count("todo"));
    let started = done + active;
    let pct = |n: usize, d: usize| if d == 0 { 0 } else { (n * 100 + d / 2) / d };
    let multiplayer = items
        .iter()
        .filter(|i| {
            fact(i, "Modes").map_or(false, |m| {
                let m = m.to_lowercase();
                m.contains("multi") || m.contains("co-op") || m.contains("cooperative")
            })
        })
        .count();
    let with_modes = items.iter().filter(|i| fact(i, "Modes").is_some()).count();
    push_group(
        &mut groups,
        "Playing",
        vec![
            (started > 0).then(|| stat("Completion rate", format!("{}%", pct(done, started)), Some(format!("{done} of {started} games started")))),
            (total > 0).then(|| stat("Backlog", todo.to_string(), Some(format!("{}% of library", pct(todo, total))))),
            (with_modes > 0).then(|| stat("Multiplayer or co-op games", multiplayer.to_string(), Some(format!("{} single-player only", with_modes - multiplayer)))),
        ],
    );

    let devs = top_counts(items.iter().flat_map(|i| fact_list(i, "Developer")));
    let pubs = top_counts(items.iter().flat_map(|i| fact_list(i, "Publisher")));
    let by_dev = ratings_by(items, |i| fact_list(i, "Developer"));
    let by_pub = ratings_by(items, |i| fact_list(i, "Publisher"));
    let done_devs = top_counts(items.iter().filter(|i| i.section == "done").flat_map(|i| fact_list(i, "Developer")));
    push_group(
        &mut groups,
        "Studios",
        vec![
            devs.first().map(|(d, n)| stat("Most-owned developer", d.clone(), Some(plural(*n, "game", "games")))),
            done_devs.first().map(|(d, n)| stat("Most-played developer", d.clone(), Some(plural(*n, "game", "games")))),
            best_average(&by_dev, 2, true).map(|(d, a, n)| stat("Highest-rated developer", d, Some(format!("{} average across {n} rated", fmt1(a))))),
            pubs.first().map(|(p, n)| stat("Most-owned publisher", p.clone(), Some(plural(*n, "game", "games")))),
            best_average(&by_pub, 2, true).map(|(p, a, n)| stat("Highest-rated publisher", p, Some(format!("{} average across {n} rated", fmt1(a))))),
            (!devs.is_empty()).then(|| stat("Different developers", devs.len().to_string(), None)),
        ],
    );

    if !devs.is_empty() {
        charts.push(Chart { title: "Top developers".into(), columns: false, bars: bars_of(&devs, 8) });
    }
    CategoryStats { category: "game".into(), total, groups, charts }
}

// -------------------------------------------------------------- overview

fn overview(by_cat: &[(&str, Vec<&Item>)], eps: &HashMap<i64, Vec<Episode>>, today: NaiveDate) -> CategoryStats {
    let all: Vec<(&str, &Item)> = by_cat.iter().flat_map(|(c, v)| v.iter().map(move |i| (*c, *i))).collect();
    let label = |c: &str| match c {
        "movie" => "Movies",
        "tv" => "TV shows",
        "book" => "Books",
        _ => "Video games",
    };
    let thirty = today - Duration::days(30);
    let rated: Vec<&(&str, &Item)> = all.iter().filter(|(_, i)| i.rating > 0).collect();
    let done: Vec<&(&str, &Item)> = all.iter().filter(|(_, i)| i.section == "done").collect();
    let done_year = done.iter().filter(|(_, i)| completed(i).map_or(false, |d| d.year() == today.year())).count();
    let done_recent = done.iter().filter(|(_, i)| completed(i).map_or(false, |d| d >= thirty && d <= today)).count();

    let movie_minutes: i64 = by_cat
        .iter()
        .filter(|(c, _)| *c == "movie")
        .flat_map(|(_, v)| v.iter())
        .filter(|i| i.section == "done")
        .filter_map(|i| fact(i, "Runtime").and_then(minutes))
        .sum();
    let mut tv_minutes = 0i64;
    for (c, v) in by_cat {
        if *c != "tv" {
            continue;
        }
        for it in v {
            let fallback = fact(it, "Runtime").and_then(minutes).unwrap_or(0);
            for e in eps.get(&it.id).map(Vec::as_slice).unwrap_or(&[]) {
                if e.watched {
                    tv_minutes += e.runtime.filter(|r| *r > 0).unwrap_or(fallback);
                }
            }
        }
    }
    let averages: Vec<(&str, f64, usize)> = by_cat
        .iter()
        .filter_map(|(c, v)| {
            let r: Vec<f64> = v.iter().filter(|i| i.rating > 0).map(|i| i.rating as f64).collect();
            mean(&r).map(|a| (*c, a, r.len()))
        })
        .collect();
    let by_title = |highest: bool| {
        let target = if highest { rated.iter().map(|(_, i)| i.rating).max() } else { rated.iter().map(|(_, i)| i.rating).min() }?;
        let names: Vec<String> = rated.iter().filter(|(_, i)| i.rating == target).map(|(c, i)| format!("{} ({})", i.title, label(c))).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        Some(stat(if highest { "Highest rated" } else { "Lowest rated" }, join_titles(&refs), Some(format!("{target} / 10"))))
    };
    let busiest = by_cat
        .iter()
        .map(|(c, v)| (*c, v.iter().filter(|i| i.section == "done" && completed(i).map_or(false, |d| d.year() == today.year())).count()))
        .filter(|(_, n)| *n > 0)
        .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(a.0)));
    let values: Vec<f64> = rated.iter().map(|(_, i)| i.rating as f64).collect();

    let mut groups = Vec::new();
    push_group(
        &mut groups,
        "Everything",
        vec![
            Some(stat("Entries in your library", all.len().to_string(), None)),
            Some(stat("Finished", done.len().to_string(), None)),
            Some(stat(&format!("Finished in {}", today.year()), done_year.to_string(), None)),
            Some(stat("Finished in the last 30 days", done_recent.to_string(), None)),
            busiest.map(|(c, n)| stat(&format!("Most active category in {}", today.year()), label(c), Some(format!("{n} finished")))),
            mean(&values).map(|a| stat("Average rating", fmt1(a), Some(format!("{} ratings", values.len())))),
            by_title(true),
            by_title(false),
        ],
    );
    let mut avg_stats: Vec<Option<Stat>> = averages
        .iter()
        .map(|(c, a, n)| Some(stat(&format!("{} average", label(c)), fmt1(*a), Some(plural(*n, "rating", "ratings")))))
        .collect();
    if let Some((c, a, _)) = averages.iter().max_by(|a, b| a.1.total_cmp(&b.1).then_with(|| b.0.cmp(a.0))) {
        avg_stats.push(Some(stat("Most loved category", label(c), Some(format!("{} average", fmt1(*a))))));
    }
    if let Some((c, a, _)) = averages.iter().min_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(b.0))) {
        if averages.len() > 1 {
            avg_stats.push(Some(stat("Toughest category", label(c), Some(format!("{} average", fmt1(*a))))));
        }
    }
    push_group(&mut groups, "Ratings by category", avg_stats);
    push_group(
        &mut groups,
        "Time",
        vec![
            (movie_minutes > 0).then(|| stat("Time watching movies", duration(movie_minutes), None)),
            (tv_minutes > 0).then(|| stat("Time watching TV", duration(tv_minutes), None)),
            (movie_minutes + tv_minutes > 0).then(|| stat("Total screen time logged", duration(movie_minutes + tv_minutes), None)),
        ],
    );

    let mut charts = vec![
        Chart {
            title: "Entries per category".into(),
            columns: false,
            bars: by_cat.iter().map(|(c, v)| Bar { label: label(c).into(), value: v.len() as f64 }).collect(),
        },
        Chart {
            title: "Average rating per category".into(),
            columns: false,
            bars: averages.iter().map(|(c, a, _)| Bar { label: label(c).into(), value: (a * 10.0).round() / 10.0 }).collect(),
        },
    ];
    let dates: Vec<NaiveDate> = done.iter().filter_map(|(_, i)| completed(i)).collect();
    charts.push(monthly_chart("Finished per month", &dates, today));
    CategoryStats { category: "all".into(), total: all.len(), groups, charts }
}

// ------------------------------------------------------------------ entry

/// Statistics for the overview and for each category. `episodes` holds every TV episode by show id.
pub fn compute(items: &[Item], episodes: &HashMap<i64, Vec<Episode>>, today: NaiveDate) -> Stats {
    let order = ["movie", "tv", "book", "game"];
    let by_cat: Vec<(&str, Vec<&Item>)> =
        order.iter().map(|c| (*c, items.iter().filter(|i| i.category == *c).collect())).collect();
    let mut categories = vec![overview(&by_cat, episodes, today)];
    for (c, v) in &by_cat {
        categories.push(match *c {
            "movie" => movies(v, today),
            "tv" => tv(v, episodes, today),
            "book" => books(v, today),
            _ => games(v, today),
        });
    }
    Stats { categories }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn item(id: i64, category: &str, section: &str, title: &str, rating: i64) -> Item {
        Item {
            id,
            category: category.into(),
            section: section.into(),
            source: "x".into(),
            external_id: None,
            title: title.into(),
            subtitle: None,
            summary: None,
            image_url: None,
            release_date: None,
            status: None,
            extra: Value::Null,
            rating,
            added_at: "2026-01-10T12:00:00+00:00".into(),
            updated_at: String::new(),
            last_refreshed: None,
            series_id: None,
            series_title: None,
            series_position: None,
            completed_at: None,
            sort_order: 0,
            tv: None,
        }
    }

    fn episode(id: i64, season: i64, watched: bool, aired: bool, at: Option<&str>, runtime: Option<i64>) -> Episode {
        Episode {
            id,
            item_id: 0,
            external_id: None,
            season,
            number: Some(id),
            name: None,
            airdate: None,
            airstamp: None,
            runtime,
            summary: None,
            image_url: None,
            watched,
            watched_at: at.map(String::from),
            aired,
        }
    }

    fn find<'a>(cat: &'a CategoryStats, label: &str) -> Option<&'a Stat> {
        cat.groups.iter().flat_map(|g| g.stats.iter()).find(|s| s.label == label)
    }

    fn category<'a>(s: &'a Stats, key: &str) -> &'a CategoryStats {
        s.categories.iter().find(|c| c.category == key).unwrap()
    }

    #[test]
    fn parses_runtimes() {
        assert_eq!(minutes("142 min"), Some(142));
        assert_eq!(minutes("2h 22m"), Some(142));
        assert_eq!(minutes("1h 05m"), Some(65));
        assert_eq!(minutes("soon"), None);
    }

    #[test]
    fn formats_durations() {
        assert_eq!(duration(45), "45 min");
        assert_eq!(duration(135), "2 hr 15 min");
        assert_eq!(duration(3 * 1440 + 5 * 60), "3 days 5 hr");
    }

    #[test]
    fn rating_stats_and_genres() {
        let mut a = item(1, "game", "done", "Alpha", 9);
        let mut b = item(2, "game", "done", "Beta", 7);
        let c = item(3, "game", "todo", "Gamma", 0);
        a.extra = json!({ "genres": ["RPG", "Indie"], "facts": [{"label": "Developer", "value": "Studio A"}] });
        b.extra = json!({ "genres": ["RPG"], "facts": [{"label": "Developer", "value": "Studio A"}] });
        a.completed_at = Some("2026-03-05".into());
        b.completed_at = Some("2026-03-20".into());
        let s = compute(&[a, b, c], &HashMap::new(), d("2026-06-01"));
        let g = category(&s, "game");
        assert_eq!(find(g, "Average rating").unwrap().value, "8.0");
        assert_eq!(find(g, "Highest rated").unwrap().value, "Alpha");
        assert_eq!(find(g, "Lowest rated").unwrap().value, "Beta");
        assert_eq!(find(g, "Most common genre").unwrap().value, "RPG");
        assert_eq!(find(g, "Highest-rated genre").unwrap().value, "RPG");
        assert_eq!(find(g, "Most-owned developer").unwrap().value, "Studio A");
        assert_eq!(find(g, "Completion rate").unwrap().value, "100%");
        assert_eq!(find(g, "Backlog").unwrap().value, "1");
        assert_eq!(find(g, "Busiest month").unwrap().value, "Mar 26");
        let ratings = g.charts.iter().find(|c| c.title == "Ratings").unwrap();
        assert_eq!(ratings.bars[8].value, 1.0);
        assert_eq!(ratings.bars[6].value, 1.0);
    }

    #[test]
    fn series_stats() {
        let mut items = Vec::new();
        for (i, (t, sec)) in [("Poke 1", "done"), ("Poke 2", "done"), ("Poke 3", "todo"), ("Solo", "done")].iter().enumerate() {
            let mut it = item(i as i64 + 1, "game", sec, t, 8);
            if t.starts_with("Poke") {
                it.series_title = Some("Pokémon".into());
            }
            items.push(it);
        }
        let s = compute(&items, &HashMap::new(), d("2026-06-01"));
        let g = category(&s, "game");
        assert_eq!(find(g, "Largest series").unwrap().value, "Pokémon");
        assert_eq!(find(g, "Most played series").unwrap().value, "Pokémon");
        assert_eq!(find(g, "Most played series").unwrap().detail.as_deref(), Some("2 of 3 played"));
    }

    #[test]
    fn tv_episode_stats() {
        let mut show = item(1, "tv", "active", "Seinfeld", 8);
        show.extra = json!({ "facts": [{"label": "Runtime", "value": "22 min"}, {"label": "Network", "value": "NBC"}] });
        let mut other = item(2, "tv", "active", "Other", 6);
        other.extra = json!({ "facts": [{"label": "Runtime", "value": "40 min"}] });
        let mut eps = HashMap::new();
        eps.insert(
            1,
            vec![
                episode(1, 1, true, true, Some("2026-05-30T10:00:00+00:00"), None),
                episode(2, 1, true, true, Some("2025-01-01T10:00:00+00:00"), Some(30)),
                episode(3, 2, false, true, None, None),
                episode(4, 2, false, false, None, None),
            ],
        );
        eps.insert(2, vec![episode(5, 1, true, true, Some("2026-05-31T10:00:00+00:00"), None)]);
        let s = compute(&[show, other], &eps, d("2026-06-01"));
        let t = category(&s, "tv");
        assert_eq!(find(t, "Episodes watched").unwrap().value, "3");
        assert_eq!(find(t, "Most episodes of a show watched").unwrap().value, "Seinfeld");
        assert_eq!(find(t, "Most episodes of a show watched").unwrap().detail.as_deref(), Some("2 episodes"));
        assert_eq!(find(t, "Time spent watching").unwrap().value, "1 hr 32 min");
        assert_eq!(find(t, "Aired but unwatched").unwrap().value, "1");
        assert_eq!(find(t, "Episodes watched in 2026").unwrap().value, "2");
        assert_eq!(find(t, "Episodes watched in the last 30 days").unwrap().value, "2");
        assert_eq!(find(t, "Most seasons").unwrap().value, "Seinfeld");
        assert_eq!(find(t, "Most common network").unwrap().value, "NBC");
    }

    #[test]
    fn movie_and_book_totals() {
        let mut m1 = item(1, "movie", "done", "Short", 7);
        m1.extra = json!({ "facts": [{"label": "Runtime", "value": "1h 30m"}, {"label": "Starring", "value": "A, B"}] });
        let mut m2 = item(2, "movie", "done", "Long", 9);
        m2.extra = json!({ "facts": [{"label": "Runtime", "value": "170 min"}, {"label": "Starring", "value": "A"}] });
        let mut b1 = item(3, "book", "done", "Thin", 6);
        b1.subtitle = Some("Ann, Bob".into());
        b1.extra = json!({ "facts": [{"label": "Pages", "value": "100"}] });
        let mut b2 = item(4, "book", "done", "Thick", 8);
        b2.subtitle = Some("Ann".into());
        b2.extra = json!({ "facts": [{"label": "Pages", "value": "600"}] });
        let s = compute(&[m1, m2, b1, b2], &HashMap::new(), d("2026-06-01"));
        let m = category(&s, "movie");
        assert_eq!(find(m, "Total time watched").unwrap().value, "4 hr 20 min");
        assert_eq!(find(m, "Longest movie watched").unwrap().value, "Long");
        assert_eq!(find(m, "Shortest movie watched").unwrap().value, "Short");
        assert_eq!(find(m, "Most-watched cast member").unwrap().value, "A");
        let b = category(&s, "book");
        assert_eq!(find(b, "Pages read").unwrap().value, "700");
        assert_eq!(find(b, "Most-read author").unwrap().value, "Ann");
        assert_eq!(find(b, "Longest book read").unwrap().value, "Thick");
        let all = category(&s, "all");
        assert_eq!(find(all, "Entries in your library").unwrap().value, "4");
        assert_eq!(find(all, "Movies average").unwrap().value, "8.0");
    }

    #[test]
    fn public_score_comparison() {
        let mut items = Vec::new();
        for (i, (mine, public)) in [(9, "7.0 / 10"), (8, "7.0 / 10"), (6, "8.0 / 10")].iter().enumerate() {
            let mut it = item(i as i64 + 1, "movie", "done", &format!("M{i}"), *mine);
            it.extra = json!({ "facts": [{"label": "TMDB score", "value": public}] });
            items.push(it);
        }
        let s = compute(&items, &HashMap::new(), d("2026-06-01"));
        let m = category(&s, "movie");
        assert_eq!(find(m, "Loved more than the public").unwrap().value, "M0");
        assert_eq!(find(m, "Liked less than the public").unwrap().value, "M2");
    }

    #[test]
    fn empty_library_does_not_panic() {
        let s = compute(&[], &HashMap::new(), d("2026-06-01"));
        assert_eq!(s.categories.len(), 5);
        assert!(category(&s, "tv").groups.iter().all(|g| !g.stats.is_empty()));
    }
}
