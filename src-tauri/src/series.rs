//! Automatic series detection for books, games, movies and TV shows.
//!
//! Games (IGDB) and movies (TMDB) are grouped only by provider collection, so entries of one
//! series join but merely similar titles do not.
//!
//! TV shows have no provider collections, so they are grouped by franchise title: the text before
//! the first ":" or " - " names the franchise, e.g. "Dexter" / "Dexter: New Blood".
//!
//! Book detection, in order of preference:
//!   1. Hardcover's own series metadata (`extra.seriesName`), matched case-insensitively.
//!   2. Title similarity: a shared leading run of words (ignoring articles/"Book 2"/numerals)
//!      plus a matching author. e.g. "Mistborn: The Final Empire" / "Mistborn: The Well of Ascension",
//!      "Harry Potter and the ..." / "Harry Potter and the ...", "Dune" / "Dune Messiah".

use std::collections::HashSet;

use rusqlite::Connection;

use crate::db;
use crate::error::AppResult;
use crate::models::Item;

const STOP: &[&str] = &[
    "the", "a", "an", "and", "of", "to", "in", "on", "at", "for", "or", "vol", "volume", "book",
    "part", "no", "series", "novel", "trilogy", "saga", "chronicles",
];

fn is_stop(w: &str) -> bool {
    STOP.contains(&w)
}

fn is_number_word(w: &str) -> bool {
    w.chars().all(|c| c.is_ascii_digit())
        || matches!(
            w,
            "i" | "ii" | "iii" | "iv" | "v" | "vi" | "vii" | "viii" | "ix" | "x"
                | "one" | "two" | "three" | "four" | "five" | "six" | "seven" | "eight" | "nine" | "ten"
        )
}

/// Lower-cased words of a title with any (parenthetical) or [bracketed] segments removed.
pub fn title_words(title: &str) -> Vec<String> {
    let mut s = String::new();
    let mut depth = 0u32;
    for c in title.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            _ if depth == 0 => s.push(c),
            _ => {}
        }
    }
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

pub struct TitleMatch {
    pub prefix: Vec<String>,
    pub content_words: usize,
}

/// If two titles share a meaningful leading phrase, returns it.
pub fn series_prefix(a: &str, b: &str) -> Option<TitleMatch> {
    let wa = title_words(a);
    let wb = title_words(b);
    if wa.is_empty() || wb.is_empty() || wa == wb {
        return None; // identical titles are probably editions, not series entries
    }
    let mut prefix: Vec<String> = wa
        .iter()
        .zip(wb.iter())
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x.clone())
        .collect();
    while let Some(last) = prefix.last() {
        if is_stop(last) || is_number_word(last) {
            prefix.pop();
        } else {
            break;
        }
    }
    let content_words = prefix.iter().filter(|w| !is_stop(w)).count();
    let ok = content_words >= 2 || (content_words == 1 && prefix.len() == 1 && prefix[0].len() >= 4);
    ok.then_some(TitleMatch { prefix, content_words })
}

pub fn pretty_name(words: &[String]) -> String {
    words
        .iter()
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn author_set(item: &Item) -> HashSet<String> {
    item.subtitle
        .as_deref()
        .unwrap_or("")
        .split(|c| c == ',' || c == ';' || c == '·')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

fn series_name_of(item: &Item) -> Option<String> {
    item.extra
        .get("seriesName")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Categories whose items can be grouped into series.
pub fn supports(category: &str) -> bool {
    matches!(category, "book" | "game" | "movie" | "tv")
}

/// Try to place an ungrouped item into a series. Returns the series id if grouped.
pub fn auto_assign(conn: &Connection, category: &str, item_id: i64) -> AppResult<Option<i64>> {
    match category {
        "book" => auto_assign_book(conn, item_id),
        "game" | "movie" => auto_assign_collection(conn, category, item_id),
        "tv" => auto_assign_tv(conn, item_id),
        _ => Ok(None),
    }
}

struct Collection {
    key: String,
    name: String,
}

fn collections_of(item: &Item) -> Vec<Collection> {
    item.extra
        .get("collections")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|c| {
                    let key = c.get("key")?.as_str()?.to_string();
                    let name = c.get("name")?.as_str()?.to_string();
                    Some(Collection { key, name })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Items join an existing series with the same provider collection, or start one with another
/// ungrouped item from that collection.
fn auto_assign_collection(conn: &Connection, category: &str, item_id: i64) -> AppResult<Option<i64>> {
    let item = db::get_item(conn, category, item_id)?;
    if item.series_id.is_some() {
        return Ok(None);
    }
    let mine = collections_of(&item);
    for c in &mine {
        if let Some(sid) = db::find_series_by_external_id(conn, category, &c.key)? {
            db::set_item_series(conn, category, item_id, Some(sid))?;
            return Ok(Some(sid));
        }
    }
    let others: Vec<Item> = db::list_items_raw(conn, category, None, true)?
        .into_iter()
        .filter(|o| o.id != item_id)
        .collect();
    for c in &mine {
        let mates: Vec<&Item> = others
            .iter()
            .filter(|o| collections_of(o).iter().any(|x| x.key == c.key))
            .collect();
        if !mates.is_empty() {
            let sid = db::create_series(conn, category, &c.name, Some(&c.key))?;
            db::set_item_series(conn, category, item_id, Some(sid))?;
            for m in mates {
                db::set_item_series(conn, category, m.id, Some(sid))?;
            }
            return Ok(Some(sid));
        }
    }
    Ok(None)
}

/// A show title split into its franchise part and whether a subtitle follows.
struct Franchise {
    name: String,
    words: Vec<String>,
    has_subtitle: bool,
}

fn franchise_of(title: &str) -> Franchise {
    let cut = [title.find(':'), title.find(" - "), title.find(" \u{2013} ")].into_iter().flatten().min();
    let name = cut.map_or(title, |i| &title[..i]).trim().to_string();
    Franchise { words: title_words(&name), name, has_subtitle: cut.is_some() }
}

/// Two shows belong together when they share a franchise name and one adds a subtitle, or when
/// the shorter title is a whole-word prefix of the longer one with at least two content words.
fn same_franchise(a: &str, b: &str) -> bool {
    let (wa, wb) = (title_words(a), title_words(b));
    if wa.is_empty() || wb.is_empty() || wa == wb {
        return false;
    }
    let (fa, fb) = (franchise_of(a), franchise_of(b));
    if !fa.words.is_empty() && fa.words == fb.words && (fa.has_subtitle || fb.has_subtitle) {
        return true;
    }
    let (short, long) = if wa.len() <= wb.len() { (&wa, &wb) } else { (&wb, &wa) };
    long.starts_with(short) && short.iter().filter(|w| !is_stop(w)).count() >= 2
}

/// Shows join the series of a same-franchise show, or start one with ungrouped ones.
fn auto_assign_tv(conn: &Connection, item_id: i64) -> AppResult<Option<i64>> {
    let item = db::get_item(conn, "tv", item_id)?;
    if item.series_id.is_some() {
        return Ok(None);
    }
    let mates: Vec<Item> = db::list_items_raw(conn, "tv", None, false)?
        .into_iter()
        .filter(|o| o.id != item_id && same_franchise(&item.title, &o.title))
        .collect();
    if let Some(sid) = mates.iter().find_map(|o| o.series_id) {
        db::set_item_series(conn, "tv", item_id, Some(sid))?;
        return Ok(Some(sid));
    }
    if mates.is_empty() {
        return Ok(None);
    }
    let mut name = franchise_of(&item.title).name;
    if !franchise_of(&item.title).has_subtitle {
        if let Some(o) = mates.iter().find(|o| franchise_of(&o.title).has_subtitle) {
            name = franchise_of(&o.title).name;
        }
    }
    let sid = db::create_series(conn, "tv", &name, None)?;
    db::set_item_series(conn, "tv", item_id, Some(sid))?;
    for m in &mates {
        db::set_item_series(conn, "tv", m.id, Some(sid))?;
    }
    Ok(Some(sid))
}

fn auto_assign_book(conn: &Connection, item_id: i64) -> AppResult<Option<i64>> {
    let item = db::get_item(conn, "book", item_id)?;
    if item.series_id.is_some() {
        return Ok(None);
    }
    let others: Vec<Item> = db::list_items_raw(conn, "book", None, false)?
        .into_iter()
        .filter(|o| o.id != item_id)
        .collect();

    // 1. Provider series metadata
    if let Some(name) = series_name_of(&item) {
        if let Some(sid) = db::find_series_by_title(conn, "book", &name)? {
            db::set_item_series(conn, "book", item_id, Some(sid))?;
            return Ok(Some(sid));
        }
        let mates: Vec<&Item> = others
            .iter()
            .filter(|o| o.series_id.is_none())
            .filter(|o| series_name_of(o).map(|n| n.eq_ignore_ascii_case(&name)).unwrap_or(false))
            .collect();
        if !mates.is_empty() {
            let sid = db::create_series(conn, "book", &name, None)?;
            db::set_item_series(conn, "book", item_id, Some(sid))?;
            for m in mates {
                db::set_item_series(conn, "book", m.id, Some(sid))?;
            }
            return Ok(Some(sid));
        }
    }

    // 2. Title similarity
    let mine = author_set(&item);
    let mut ungrouped_candidate: Option<(&Item, Vec<String>)> = None;
    for o in &others {
        let Some(m) = series_prefix(&item.title, &o.title) else { continue };
        let theirs = author_set(o);
        let author_ok = match (mine.is_empty(), theirs.is_empty()) {
            (false, false) => !mine.is_disjoint(&theirs),
            _ => m.content_words >= 2, // unknown author: only accept strong title matches
        };
        if !author_ok {
            continue;
        }
        if let Some(sid) = o.series_id {
            db::set_item_series(conn, "book", item_id, Some(sid))?;
            return Ok(Some(sid));
        }
        if ungrouped_candidate.is_none() {
            ungrouped_candidate = Some((o, m.prefix));
        }
    }
    if let Some((o, prefix)) = ungrouped_candidate {
        let sid = db::create_series(conn, "book", &pretty_name(&prefix), None)?;
        db::set_item_series(conn, "book", item_id, Some(sid))?;
        db::set_item_series(conn, "book", o.id, Some(sid))?;
        return Ok(Some(sid));
    }
    Ok(None)
}

/// Run detection across every ungrouped item. Returns how many items were grouped.
pub fn auto_group_all(conn: &Connection, category: &str) -> AppResult<usize> {
    let ids: Vec<i64> = db::list_items_raw(conn, category, None, true)?.iter().map(|i| i.id).collect();
    let mut n = 0;
    for id in ids {
        if auto_assign(conn, category, id)?.is_some() {
            n += 1;
        }
    }
    Ok(n)
}
#[cfg(test)]
mod tv_tests {
    use super::same_franchise;

    #[test]
    fn dexter_entries_group() {
        let t = ["Dexter", "Dexter: New Blood", "Dexter: Resurrection", "Dexter: Original Sin"];
        for a in t {
            for b in t {
                assert_eq!(same_franchise(a, b), a != b, "{a} / {b}");
            }
        }
    }

    #[test]
    fn spin_offs_group() {
        assert!(same_franchise("Star Trek: Discovery", "Star Trek: Picard"));
        assert!(same_franchise("Star Trek", "Star Trek: Strange New Worlds"));
        assert!(same_franchise("Law & Order", "Law & Order: SVU"));
        assert!(same_franchise("Love Island", "Love Island USA"));
    }

    #[test]
    fn unrelated_titles_do_not_group() {
        assert!(!same_franchise("Love Island", "Love, Death & Robots"));
        assert!(!same_franchise("House", "House of Cards"));
        assert!(!same_franchise("The Office (US)", "The Office (UK)"));
        assert!(!same_franchise("Fargo", "Breaking Bad"));
    }
}
