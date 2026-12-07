// SPDX-License-Identifier: GPL-2.0-or-later
//! Bounded dashboard projections: scan article metadata, never fault article bodies.
use crate::{Db, Feed, Scope, Value};
use day_persistence::DbError;
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct PollingFeed {
    pub id: u64,
    pub title: String,
    pub interval: i64,
    pub next: Option<i64>,
    pub retry_after: Option<i64>,
    pub last_checked: Option<i64>,
    pub failed: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dashboard {
    /// Sorted SQLite rowids of the articles represented by these metrics and the word cloud.
    pub article_ids: Arc<[i64]>,
    pub feed_id: Option<u64>,
    /// Feed IDs represented by articles in this selection.
    pub publishers: HashSet<u64>,
    pub title: String,
    pub description: Option<String>,
    pub site_url: Option<String>,
    pub feed_url: Option<String>,
    pub total: u64,
    pub unread: u64,
    pub starred: u64,
    pub words: u64,
    pub authors: usize,
    pub feeds: Vec<PollingFeed>,
}

/// The visible part of stored article HTML, preserving words that span inline tags.
fn visible_text(html: &str) -> String {
    let mut text = String::new();
    let mut tag = String::new();
    let mut in_tag = false;
    let mut skip = false;
    for c in html.chars() {
        match c {
            '<' => {
                in_tag = true;
                tag.clear();
            }
            '>' if in_tag => {
                in_tag = false;
                let name = tag
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                match name.trim_end_matches('/') {
                    "script" | "style" => skip = true,
                    "/script" | "/style" => skip = false,
                    "p" | "/p" | "div" | "/div" | "br" | "li" | "/li" | "h1" | "/h1" | "h2"
                    | "/h2" => text.push(' '),
                    _ => {}
                }
            }
            _ if in_tag => tag.push(c),
            _ if !skip => text.push(c),
            _ => {}
        }
    }
    // Common non-breaking/spacing entities must be boundaries, not artificial words.
    text.replace("&nbsp;", " ")
        .replace("&#160;", " ")
        .replace("&#xA0;", " ")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&mdash;", " ")
        .replace("&ndash;", " ")
}

pub fn word_count(html: &str) -> u32 {
    visible_text(html)
        .split_whitespace()
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .count()
        .min(u32::MAX as usize) as u32
}

fn tokens(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_alphanumeric() || is_combining_mark(c)))
        .filter(|token| !token.is_empty())
}

/// Index each visible spelling once per body. The cloud only needs evidence that the article
/// mentions a term, plus its original spelling for display.
pub(crate) fn body_cloud_words(html: &str) -> String {
    let text = visible_text(html);
    let mut seen = HashSet::new();
    tokens(&text)
        .filter(|token| seen.insert(*token))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Base selection shared by the overview, word cloud and candidate availability.
const SUBSCRIBED_ARTICLES: &str =
    "FROM articles a JOIN feeds f ON f.id = a.feed WHERE f.unsubscribed = 0";

/// The scope restriction on the subscribed articles, with its parameters.
fn scope_predicate(scope: Scope, now: i64) -> (&'static str, Vec<Value>) {
    match scope {
        Scope::All => ("1", vec![]),
        Scope::Unread => ("a.is_read = 0", vec![]),
        Scope::Starred => ("a.is_starred = 1", vec![]),
        Scope::Today => (
            "a.published_at >= ? AND a.published_at <= ?",
            vec![Value::Int(daynews_time::start_of_day(now)), Value::Int(now)],
        ),
        Scope::Feed(id) => ("a.feed = ?", vec![Value::Int(id as i64)]),
        Scope::Folder(id) => ("f.folder = ?", vec![Value::Int(id as i64)]),
        Scope::Tag(id) => (
            "a.id IN (SELECT article_id FROM article_tags WHERE tag_id = ?)",
            vec![Value::Int(id as i64)],
        ),
    }
}

/// A dashboard word in its original spelling, with its relevance in the selected scope.
#[derive(Clone, Debug, PartialEq)]
pub struct CloudWord {
    pub word: String,
    pub score: u64,
}

/// Availability belongs to one selection and scope, even if another request is in flight.
#[derive(Clone, Debug, PartialEq)]
pub struct CloudMatches {
    pub scope: Scope,
    pub selected: Vec<String>,
    pub available: HashSet<String>,
}

/// Fold a word the way the search index does (`unicode61 remove_diacritics 2`): lowercase,
/// with combining accents dropped, so "École" and "ecole" are one term. The precomposed
/// letters of the Latin alphabets fold through their decomposition table below; a letter with
/// no table entry keeps its accent, as the index's does.
pub fn fold(word: &str) -> String {
    if word.is_ascii() {
        return word.to_ascii_lowercase();
    }
    word.chars()
        .flat_map(char::to_lowercase)
        .filter(|c| !is_combining_mark(*c))
        .map(strip_accent)
        .collect()
}

fn is_combining_mark(c: char) -> bool {
    matches!(c, '\u{0300}'..='\u{036F}' | '\u{1AB0}'..='\u{1AFF}' | '\u{1DC0}'..='\u{1DFF}'
        | '\u{20D0}'..='\u{20FF}' | '\u{FE20}'..='\u{FE2F}')
}

/// The unaccented base of a precomposed Latin letter (Latin-1 Supplement and Latin
/// Extended-A, already lowercase), the letters feeds in Latin-alphabet languages use.
fn strip_accent(c: char) -> char {
    const FROM: &str =
        "àáâãäåāăąçćĉċčďđèéêëēĕėęěĝğġģĥħìíîïĩīĭįıĵķĺļľŀłñńņňòóôõöøōŏőŕŗřśŝşšţťŧùúûüũūŭůűųŵýÿŷźżž";
    const TO: &str =
        "aaaaaaaaacccccddeeeeeeeeegggghhiiiiiiiiijklllllnnnnoooooooooorrrsssstttuuuuuuuuuuwyyyzzz";
    FROM.chars()
        .position(|f| f == c)
        .and_then(|i| TO.chars().nth(i))
        .unwrap_or(c)
}

/// The vendored stopword lists (data/stopwords/README.md), folded like the index's terms.
fn stopwords() -> &'static [(&'static str, HashSet<String>)] {
    macro_rules! lists {
        ($($lang:literal),* $(,)?) => {
            [$(($lang, include_str!(concat!("../data/stopwords/", $lang, ".txt")))),*]
        };
    }
    static LISTS: std::sync::OnceLock<Vec<(&'static str, HashSet<String>)>> =
        std::sync::OnceLock::new();
    LISTS.get_or_init(|| {
        lists!(
            "af", "ar", "bg", "bn", "br", "ca", "cs", "da", "de", "el", "en", "eo", "es", "et",
            "eu", "fa", "fi", "fr", "ga", "gl", "gu", "ha", "he", "hi", "hr", "hu", "hy", "id",
            "it", "ku", "la", "lt", "lv", "mr", "ms", "nl", "no", "pl", "pt", "ro", "ru", "sk",
            "sl", "so", "st", "sv", "sw", "tl", "tr", "uk", "ur", "vi", "yo", "zu",
        )
        .into_iter()
        .map(|(lang, text)| (lang, text.lines().map(fold).collect()))
        .collect()
    })
}

/// Words left in summaries by HTML and feed boilerplate rather than by their writers.
const MARKUP: &[&str] = &[
    "href",
    "http",
    "https",
    "www",
    "com",
    "org",
    "net",
    "html",
    "htm",
    "img",
    "src",
    "alt",
    "div",
    "span",
    "class",
    "style",
    "width",
    "height",
    "nbsp",
    "amp",
    "quot",
    "apos",
    "rel",
    "noopener",
    "noreferrer",
    "target",
    "blank",
    "jpg",
    "jpeg",
    "png",
    "gif",
    "webp",
    "svg",
    "utm",
    "figure",
    "figcaption",
    "strong",
    "appeared",
];

/// The stopword languages of a cloud: the language whose list covers the most of `terms`,
/// weighted by count, and any other that covers at least a quarter as much (a library that
/// mixes two languages loses both sets of articles). `fallback` (an ISO 639-1 code) answers
/// when no list matches at all.
fn cloud_languages(terms: &[(String, u64)], fallback: &str) -> Vec<&'static HashSet<String>> {
    let scores: Vec<(u64, &HashSet<String>)> = stopwords()
        .iter()
        .map(|(_, list)| {
            let score = terms
                .iter()
                .filter(|(term, _)| list.contains(term))
                .map(|(_, n)| n)
                .sum();
            (score, list)
        })
        .collect();
    let best = scores.iter().map(|(score, _)| *score).max().unwrap_or(0);
    if best == 0 {
        return stopwords()
            .iter()
            .filter(|(lang, _)| *lang == fallback)
            .map(|(_, list)| list)
            .collect();
    }
    scores
        .into_iter()
        .filter(|(score, _)| *score * 4 >= best)
        .map(|(_, list)| list)
        .collect()
}

/// The fewest articles a feed needs before a term in most of them counts as its boilerplate.
const BOILERPLATE_FEED: u64 = 8;

/// Whether a term can stand in a word cloud: three characters or more, with a letter.
fn cloud_term(term: &str) -> bool {
    term.chars().count() >= 3 && term.chars().any(char::is_alphabetic) && !MARKUP.contains(&term)
}

/// The spelling a word cloud shows for one term, from how often each spelling occurs.
/// Headlines capitalize ordinary words, so a lowercase spelling seen at least a third as often
/// as the most common one wins; a name or an acronym ("Microsoft", "NASA") is rarely lowercase
/// and keeps its capitals.
fn spelling(forms: &BTreeMap<String, u64>) -> String {
    let Some((top, top_count)) = forms.iter().max_by_key(|(_, n)| **n) else {
        return String::new();
    };
    forms
        .iter()
        .filter(|(form, _)| form.chars().all(|c| !c.is_uppercase()))
        .max_by_key(|(_, n)| **n)
        .filter(|(_, n)| **n * 3 >= *top_count)
        .map_or(top, |(form, _)| form)
        .clone()
}

#[derive(Default)]
pub struct DashboardCache {
    key: Option<(u64, i64, Scope)>,
    articles: Dashboard,
}
impl Db {
    fn dashboard_article_ids(&self, scope: Scope, now: i64) -> Result<Vec<i64>, DbError> {
        let (predicate, parameters) = scope_predicate(scope, now);
        let mut ids = Vec::new();
        self.container.try_with_connection(|conn| {
            conn.query(
                &format!("SELECT a.id {SUBSCRIBED_ARTICLES} AND ({predicate}) ORDER BY a.id"),
                &parameters,
                &mut |row| ids.push(row.get(0).as_int().expect("article rowid")),
            )
        })?;
        Ok(ids)
    }

    /// The highest-scoring words in the selected articles. Both FTS vocabularies fold case
    /// and accents. Recover original spellings only for the words that will be displayed.
    /// `fallback` is the reader's language for scopes too small to identify a language.
    pub fn word_cloud(
        &self,
        scope: Scope,
        now: i64,
        limit: usize,
        fallback: &str,
    ) -> Result<Vec<CloudWord>, DbError> {
        self.word_cloud_for_articles(&self.dashboard_article_ids(scope, now)?, limit, fallback)
    }

    /// Rank the exact membership captured by the overview, even if a newer commit is queued.
    pub fn word_cloud_for_articles(
        &self,
        article_ids: &[i64],
        limit: usize,
        fallback: &str,
    ) -> Result<Vec<CloudWord>, DbError> {
        if article_ids.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        // One bound array also handles selections larger than SQLite's parameter limit.
        let selection = Value::Text(serde_json::to_string(article_ids).expect("integer array"));
        let predicate = "a.id IN (SELECT value FROM json_each(?))";
        // A body mention starts at 4 points. The first title and summary mentions add 12 and
        // 8 respectively, even if the feed supplies the same description as its body. Further
        // mentions in the metadata add at most 3 points altogether. A feed's strongest article
        // gets full weight (three shares) and its other articles get two shares each.
        // Build membership once and probe it by document ID while scanning each vocabulary.
        // Starting at each article would rescan the vocabulary for every document.
        let mut terms: Vec<(String, u64)> = Vec::new();
        self.container.try_with_connection(|conn| {
            conn.query(
                &format!(
                    "WITH scoped AS MATERIALIZED (
                        SELECT a.id, a.feed FROM articles a WHERE {predicate}
                     ), hits AS (
                        SELECT v.term, v.doc, v.col FROM articles_fts_terms v
                        WHERE v.col IN ('title', 'summary')
                        UNION ALL
                        SELECT v.term, v.doc, v.col FROM article_bodies_fts_terms v
                        WHERE v.col = 'cloud_words'
                     ), per_article AS (
                        SELECT h.term, s.feed, h.doc,
                               max(h.col = 'title') AS title, max(h.col = 'summary') AS summary,
                               count(*) FILTER (WHERE h.col IN ('title', 'summary')) AS mentions
                        FROM hits h CROSS JOIN scoped s ON s.id = h.doc
                        GROUP BY h.term, s.feed, h.doc
                     ), scores AS (
                        SELECT term, feed, title, 4 + 12 * title + 8 * summary
                               + min(3, mentions - title - summary) AS score FROM per_article
                     ), per_feed AS (
                        SELECT term, feed, count(*) AS articles, max(title) AS in_title,
                               2 * sum(score) + max(score) AS score FROM scores GROUP BY term, feed
                     ), sizes AS (
                        SELECT feed, count(*) AS size FROM scoped GROUP BY feed
                     )
                     SELECT term, sum(score) AS weight FROM per_feed JOIN sizes USING (feed)
                     WHERE in_title OR size < {BOILERPLATE_FEED} OR articles * 2 <= size
                     GROUP BY term ORDER BY weight DESC, term LIMIT 2000"
                ),
                std::slice::from_ref(&selection),
                &mut |row| {
                    if let Ok(term) = row.get(0).as_text() {
                        terms.push((term.to_owned(), row.get(1).as_int().unwrap_or(0) as u64));
                    }
                },
            )
        })?;
        let languages = cloud_languages(&terms[..terms.len().min(400)], fallback);
        terms.retain(|(term, _)| {
            cloud_term(term) && !languages.iter().any(|list| list.contains(term))
        });
        terms.truncate(limit);
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        // Original spellings: every spelling of each kept term in the articles that contain one,
        // tokenized as the index tokenizes (letters, digits and combining marks).
        let wanted: HashSet<&str> = terms.iter().map(|(term, _)| term.as_str()).collect();
        let mut spellings: BTreeMap<String, BTreeMap<String, u64>> = BTreeMap::new();
        let matcher = terms
            .iter()
            .map(|(term, _)| format!("\"{}\"", term.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" OR ");
        let mut spelled_parameters = vec![selection];
        spelled_parameters.push(Value::Text(matcher.clone()));
        spelled_parameters.push(Value::Text(format!("cloud_words : ({matcher})")));
        self.container.try_with_connection(|conn| {
            conn.query(
                &format!(
                    "SELECT a.title, a.summary, b.cloud_words FROM articles a \
                     LEFT JOIN article_bodies b ON b.id = a.id WHERE {predicate} AND a.id IN \
                     (SELECT rowid FROM articles_fts WHERE articles_fts MATCH ? UNION \
                      SELECT rowid FROM article_bodies_fts WHERE article_bodies_fts MATCH ?) LIMIT 5000"
                ),
                &spelled_parameters,
                &mut |row| {
                    for column in 0..3 {
                        let value = row.get(column);
                        let Ok(text) = value.as_text() else {
                            continue;
                        };
                        for token in tokens(text) {
                            let folded = fold(token);
                            if wanted.contains(folded.as_str()) {
                                *spellings
                                    .entry(folded)
                                    .or_default()
                                    .entry(token.to_owned())
                                    .or_default() += 1;
                            }
                        }
                    }
                },
            )
        })?;
        Ok(terms
            .into_iter()
            .map(|(term, score)| CloudWord {
                word: spellings.get(&term).map(spelling).unwrap_or(term),
                score,
            })
            .collect())
    }

    /// One statement for the whole cloud. Materialize the selected articles once. Probe
    /// the metadata and body posting lists for each candidate, stopping at the first shared
    /// document. This reads index rowids, including author and HTML hits just like the timeline.
    pub fn cloud_matches(
        &self,
        scope: Scope,
        now: i64,
        selected: &[String],
        candidates: &[CloudWord],
    ) -> Result<CloudMatches, DbError> {
        let mut result = CloudMatches {
            scope,
            selected: selected.to_vec(),
            available: HashSet::new(),
        };
        if candidates.is_empty() || selected.is_empty() {
            result
                .available
                .extend(candidates.iter().map(|w| w.word.clone()));
            return Ok(result);
        }
        // The timeline's Today filter has a lower bound only. The dashboard's publication
        // statistics also exclude future dates, so use the timeline boundary for searches.
        let (predicate, mut args) = if scope == Scope::Today {
            (
                "a.published_at >= ?",
                vec![Value::Int(daynews_time::start_of_day(now))],
            )
        } else {
            scope_predicate(scope, now)
        };
        let mut sql = format!(
            "WITH matching(id) AS MATERIALIZED (
            SELECT a.id {SUBSCRIBED_ARTICLES} AND ({predicate})"
        );
        for term in selected {
            sql.push_str(
                " AND a.id IN (SELECT rowid FROM articles_fts(?)
                UNION ALL SELECT rowid FROM article_bodies_fts(?))",
            );
            let phrase = crate::exact_fts_word(term);
            args.extend([Value::Text(phrase.clone()), Value::Text(phrase)]);
        }
        sql.push_str("), candidates(idx,phrase) AS (VALUES ");
        for (i, term) in candidates.iter().enumerate() {
            if i > 0 {
                sql.push(',');
            }
            use std::fmt::Write as _;
            write!(&mut sql, "({i},?)").expect("write to string");
            args.push(Value::Text(crate::exact_fts_word(&term.word)));
        }
        // Keep membership as an indexed lookup on the materialized set. An IN constraint
        // on the virtual table's rowid can instead restart the FTS cursor for every document.
        sql.push_str(
            ") SELECT c.idx FROM candidates c WHERE EXISTS (SELECT 1 FROM matching)
            AND (EXISTS (SELECT 1 FROM articles_fts(c.phrase) hit
                  WHERE EXISTS (SELECT 1 FROM matching m WHERE m.id=hit.rowid))
             OR EXISTS (SELECT 1 FROM article_bodies_fts(c.phrase) hit
                  WHERE EXISTS (SELECT 1 FROM matching m WHERE m.id=hit.rowid)))",
        );
        self.container.try_with_connection(|conn| {
            conn.query(&sql, &args, &mut |row| {
                if let Ok(index) = row.get(0).as_int() {
                    result
                        .available
                        .insert(candidates[index as usize].word.clone());
                }
            })
        })?;
        Ok(result)
    }

    pub fn dashboard(&self, scope: Scope, now: i64) -> Result<Dashboard, DbError> {
        self.dashboard_cached(scope, now, &mut DashboardCache::default())
    }
    pub fn dashboard_cached(
        &self,
        scope: Scope,
        now: i64,
        cache: &mut DashboardCache,
    ) -> Result<Dashboard, DbError> {
        let key = (
            self.container.cache::<crate::Article>().version(),
            daynews_time::start_of_day(now),
            scope,
        );
        // A subscription, folder or tag membership can change without an Article write.
        let mut result = if cache.key == Some(key)
            && *cache.articles.article_ids == self.dashboard_article_ids(scope, now)?
        {
            cache.articles.clone()
        } else {
            let mut result = Dashboard::default();
            let mut ids = Vec::new();
            let mut authors = HashSet::new();
            let (predicate, parameters) = scope_predicate(scope, now);
            self.container.try_with_connection(|conn| {
                conn.query(
                    &format!(
                        "SELECT a.feed, a.word_count, a.is_read, a.is_starred, a.author, a.id
                         {SUBSCRIBED_ARTICLES} AND ({predicate}) ORDER BY a.id"
                    ),
                    &parameters,
                    &mut |row| {
                        result
                            .publishers
                            .insert(row.get(0).as_int().unwrap_or(0) as u64);
                        result.words += row.get(1).as_int().unwrap_or(0).max(0) as u64;
                        ids.push(row.get(5).as_int().expect("article rowid"));
                        result.unread += u64::from(row.get(2).as_int().unwrap_or(0) == 0);
                        result.starred += u64::from(row.get(3).as_int().unwrap_or(0) != 0);
                        if let Ok(author) = row.get(4).as_text()
                            && !author.trim().is_empty()
                        {
                            authors.insert(author.to_owned());
                        }
                    },
                )
            })?;
            result.total = ids.len() as u64;
            result.article_ids = ids.into();
            result.authors = authors.len();
            cache.key = Some(key);
            cache.articles = result.clone();
            result
        };
        let feeds = self
            .container
            .query::<Feed>()
            .filter(Feed::unsubscribed().eq(false))
            .sort(Feed::position().asc())
            .sort(Feed::title().asc())
            .live()
            .try_collect()?;
        for feed in feeds {
            let relevant = match scope {
                Scope::Feed(id) => id == feed.id,
                Scope::All | Scope::Unread | Scope::Today | Scope::Starred => true,
                _ => result.publishers.contains(&feed.id),
            };
            if let Scope::Feed(id) = scope
                && id == feed.id
            {
                result.feed_id = Some(feed.id);
                result.title = feed.title.clone();
                result.description = feed.description.clone();
                result.site_url = feed.site_url.clone();
                result.feed_url = Some(feed.feed_url.clone());
            }
            if relevant {
                result.feeds.push(PollingFeed {
                    id: feed.id,
                    title: feed.title,
                    interval: crate::polling::interval(feed.publication_history.as_deref(), now),
                    next: feed.next_poll_at,
                    retry_after: feed.retry_after,
                    last_checked: feed.last_fetched_at,
                    failed: feed.last_error.is_some(),
                });
            }
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conditional_metadata_changes_do_not_rescan_dashboard_articles() {
        use std::sync::{Arc, Mutex};
        let statements = Arc::new(Mutex::new(Vec::<String>::new()));
        let recorder = statements.clone();
        let db = Db::from_driver(
            day_persistence::Sqlite::memory()
                .trace_sql(move |sql| recorder.lock().unwrap().push(sql.to_owned())),
        )
        .unwrap();
        let url = "https://fixture.example/dashboard-cache";
        let feed = db.add_feed(url, "Fixture", None);
        db.upsert_articles(
            feed,
            url,
            &[crate::IncomingArticle {
                guid: "fixture-one".into(),
                content_html: Some("<p>A synthetic fixture.</p>".into()),
                published: Some(100),
                title: None,
                url: None,
                author: None,
                summary: None,
            }],
        );
        let mut cache = DashboardCache::default();
        let first = db
            .dashboard_cached(Scope::Feed(feed), 200, &mut cache)
            .unwrap();
        assert_eq!(first.total, 1);
        db.feed_checked(feed, None, None);
        statements.lock().unwrap().clear();
        let checked = db
            .dashboard_cached(Scope::Feed(feed), 200, &mut cache)
            .unwrap();
        assert_eq!(checked.words, first.words);
        assert!(
            !statements
                .lock()
                .unwrap()
                .iter()
                .any(|sql| sql.contains("SELECT a.feed, a.word_count")),
            "a successful conditional check must reuse article aggregates"
        );
        db.set_read(crate::article_id(url, "fixture-one"), true)
            .unwrap();
        statements.lock().unwrap().clear();
        let changed = db
            .dashboard_cached(Scope::Feed(feed), 200, &mut cache)
            .unwrap();
        assert_eq!(changed.unread, 0);
        assert!(
            statements
                .lock()
                .unwrap()
                .iter()
                .any(|sql| sql.contains("SELECT a.feed, a.word_count"))
        );
    }
    #[test]
    fn publisher_identity_survives_duplicate_titles_and_cached_scope_changes() {
        let db = Db::from_driver(day_persistence::Sqlite::memory()).unwrap();
        let mut ids = Vec::new();
        for url in ["https://fixture.example/one", "https://fixture.example/two"] {
            let id = db.add_feed(url, "Same fixture title", None);
            db.upsert_articles(
                id,
                url,
                &[crate::IncomingArticle {
                    guid: "fixture".into(),
                    published: Some(100),
                    content_html: None,
                    title: None,
                    url: None,
                    author: None,
                    summary: None,
                }],
            );
            ids.push(id);
        }
        let mut cache = DashboardCache::default();
        let aggregate = db.dashboard_cached(Scope::All, 200, &mut cache).unwrap();
        assert_eq!(aggregate.feed_id, None);
        assert_eq!(aggregate.publishers, ids.iter().copied().collect());
        for id in ids {
            let feed = db
                .dashboard_cached(Scope::Feed(id), 200, &mut cache)
                .unwrap();
            assert_eq!(feed.feed_id, Some(id));
            assert_eq!(feed.publishers, HashSet::from([id]));
        }
    }
    #[test]
    fn visible_text_word_counts() {
        assert_eq!(
            word_count(
                "<p>Hello <b>beautiful</b> world.</p><p>Second&nbsp;paragraph.</p><script>ignored text</script>"
            ),
            5
        );
        assert_eq!(word_count("hel<b>lo</b> &amp; goodbye"), 2);
        assert_eq!(word_count(""), 0);
    }
}
