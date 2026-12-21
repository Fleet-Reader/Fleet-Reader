// SPDX-License-Identifier: GPL-2.0-or-later
//! The store's contracts, headless: deterministic identity, read-state preservation across
//! refreshes, scoped timelines, two-shadow full-text search, deep cascades, tags, retention,
//! and live count badges.

use day_reactive::Binding;
use daynews_db::{
    Article, ArticleFields, Db, FeedFields, FolderFields, IncomingArticle, Scope, article_id,
};

fn item(guid: &str, title: &str, body: &str, published: i64) -> IncomingArticle {
    IncomingArticle {
        guid: guid.into(),
        title: Some(title.into()),
        url: Some(format!("https://e.example/{guid}")),
        author: Some("Ada".into()),
        published: Some(published),
        summary: Some(body.into()),
        content_html: Some(format!("<p>{body}</p>")),
    }
}

fn titles(db: &Db, scope: Scope, search: &str) -> Vec<String> {
    let q = db.timeline(scope, search, 50);
    let store = db.container.cache::<Article>();
    q.ids()
        .iter()
        .map(|id| {
            let _ = db.container.get::<Article>(*id);
            store.with_untracked(|k| {
                k.get(id.handle())
                    .and_then(|a| a.title.clone())
                    .unwrap_or_default()
            })
        })
        .collect()
}

#[test]
fn subscribing_twice_is_idempotent() {
    let db = Db::open_in_memory().unwrap();
    let a = db.add_feed("https://e.example/f", "Example", None);
    let b = db.add_feed("https://e.example/f", "Different name", None);
    assert_eq!(a, b, "same URL must not create a second subscription");
    assert_eq!(db.container.table_count::<daynews_db::Feed>().unwrap(), 1);
}

/// The property the whole reader depends on: re-importing the same items must not resurrect
/// articles the user already read.
#[test]
fn refresh_preserves_read_state_and_adds_only_new() {
    let db = Db::open_in_memory().unwrap();
    let url = "https://e.example/f";
    let f = db.add_feed(url, "Example", None);
    let first = vec![
        item("a", "Alpha", "one", 100),
        item("b", "Beta", "two", 200),
    ];
    assert_eq!(db.upsert_articles(f, url, &first), 2);

    db.set_read(article_id(url, "b"), true).unwrap();
    let unread = db.unread_count(Scope::All);
    assert_eq!(unread.get_untracked(), 1);

    // The same feed again, plus one new item.
    let second = vec![
        item("a", "Alpha", "one", 100),
        item("b", "Beta", "two", 200),
        item("c", "Gamma", "three", 300),
    ];
    assert_eq!(db.upsert_articles(f, url, &second), 1, "only the new item");
    assert_eq!(db.count(Scope::All).get_untracked(), 3);
    assert_eq!(unread.get_untracked(), 2, "the read article stays read");
}

#[test]
fn timeline_is_newest_first_and_scopes_filter() {
    let db = Db::open_in_memory().unwrap();
    let f1 = db.add_feed("https://a.example/f", "A", None);
    let _f2 = db.add_feed("https://b.example/f", "B", None);
    db.upsert_articles(f1, "https://a.example/f", &[item("1", "Older", "x", 100)]);
    db.upsert_articles(
        daynews_db::feed_id("https://b.example/f"),
        "https://b.example/f",
        &[item("2", "Newer", "y", 900)],
    );

    assert_eq!(titles(&db, Scope::All, ""), ["Newer", "Older"]);
    assert_eq!(titles(&db, Scope::Feed(f1), ""), ["Older"]);
}

#[test]
fn full_text_search_matches_title_and_body_across_two_shadows() {
    let db = Db::open_in_memory().unwrap();
    let url = "https://e.example/f";
    let f = db.add_feed(url, "E", None);
    db.upsert_articles(
        f,
        url,
        &[
            item("1", "Reticulating splines", "nothing here", 100),
            item("2", "Unrelated", "a body mentioning parallax", 200),
        ],
    );

    assert_eq!(titles(&db, Scope::All, "splines"), ["Reticulating splines"]);
    // `parallax` lives only in the body, a different model, reached through the body index's
    // matches (a body shares its article's id).
    assert_eq!(titles(&db, Scope::All, "parallax"), ["Unrelated"]);
    // Live-as-you-type: a partial last token still matches.
    assert_eq!(titles(&db, Scope::All, "retic").len(), 1);
    // Punctuation is searched for, not read as FTS syntax.
    assert_eq!(titles(&db, Scope::All, "\"quoted -thing").len(), 0);
    assert_eq!(titles(&db, Scope::All, "zzzznotfound").len(), 0);
    // Diacritics fold through the declared tokenizer.
    db.upsert_articles(f, url, &[item("3", "École buissonnière", "z", 300)]);
    assert_eq!(titles(&db, Scope::All, "ecole"), ["École buissonnière"]);
}

/// The dashboard's word cloud: words from titles and summaries in their own spelling, without
/// the language's stopwords, a feed's boilerplate, or markup.
#[test]
fn word_cloud_ranks_meaningful_words_in_their_own_spelling() {
    let db = Db::open_in_memory().unwrap();
    let url = "https://e.example/w";
    let f = db.add_feed(url, "W", None);
    let items: Vec<_> = (0..10)
        .map(|i| {
            let (title, body) = match i {
                0..3 => ("The Rust compiler", "École gardens and the borrow checker"),
                3..5 => ("The Rust compiler", "Notes on the borrow checker"),
                9 => ("Garden tomatoes", "Ripe tomatoes in the école garden"),
                _ => ("Garden tomatoes", "Ripe tomatoes in the garden"),
            };
            item(
                &i.to_string(),
                title,
                &format!("{body}. Comments URL: https://news.example/item?id={i}"),
                100 + i,
            )
        })
        .collect();
    db.upsert_articles(f, url, &items);
    let words = db.word_cloud(Scope::Feed(f), 1_000, 50, "en").unwrap();
    let score = |w: &str| words.iter().find(|c| c.word == w).map(|c| c.score);
    // A name keeps its capital; a word seen lowercase a third as often as capitalized (as
    // headlines and sentence starts capitalize it) takes its lowercase spelling, accent kept.
    assert!(score("Rust").is_some());
    assert!(score("tomatoes").unwrap() > score("Rust").unwrap());
    assert!(score("école").is_some());
    // Stopwords, the feed's boilerplate (in every article) and short or markup terms are gone.
    for gone in [
        "the", "and", "Comments", "comments", "URL", "url", "item", "https", "id",
    ] {
        assert_eq!(score(gone), None, "{gone} should not be in the cloud");
    }
    // Highest score first.
    assert!(words.windows(2).all(|w| w[0].score >= w[1].score));
}

/// Synthetic retained articles reproduce an empty All Unread timeline with a nonempty store.
#[test]
fn unread_overview_tracks_exact_visible_membership() {
    use daynews_db::{Feed, dashboard::DashboardCache};
    let db = Db::open_in_memory().unwrap();
    let url = "https://fixture.example/unread";
    let feed = db.add_feed(url, "Subscribed fixture", None);
    let other_url = "https://fixture.example/retained";
    let other = db.add_feed(other_url, "Retained fixture", None);
    db.upsert_articles(
        feed,
        url,
        &[item("a", "Quartz", "", 100), item("b", "Jasper", "", 100)],
    );
    db.upsert_articles(other, other_url, &[item("c", "Topaz", "", 100)]);
    let a = article_id(url, "a");
    let b = article_id(url, "b");
    db.set_read(b, true).unwrap();
    let mut cache = DashboardCache::default();
    let mut overview = || db.dashboard_cached(Scope::Unread, 200, &mut cache).unwrap();
    let cloud = |ids: &[i64]| {
        db.word_cloud_for_articles(ids, 90, "en")
            .unwrap()
            .into_iter()
            .map(|w| w.word)
            .collect::<Vec<_>>()
    };
    let original = overview();
    assert_eq!(original.total, 2);
    // WebDAV retains the second feed's rows and changes only its subscription flag.
    let retained = db.container.get::<Feed>(other).unwrap();
    retained.unsubscribed().write(true);
    let quartz = overview();
    assert_eq!((quartz.total, quartz.unread), (1, 1));
    assert_eq!(
        quartz.feeds.iter().map(|f| f.id).collect::<Vec<_>>(),
        [feed]
    );
    assert_eq!(cloud(&quartz.article_ids), ["Quartz"]);
    db.set_read(a, true).unwrap();
    db.set_read(b, false).unwrap();
    let jasper = overview();
    assert_eq!(jasper.total, quartz.total);
    assert_ne!(jasper.article_ids, quartz.article_ids);
    assert_eq!(cloud(&jasper.article_ids), ["Jasper"]);
    db.set_read(b, true).unwrap();
    let empty = overview();
    assert_eq!(empty.total, 0);
    assert_eq!(empty.unread, 0);
    assert!(empty.publishers.is_empty());
    assert!(empty.article_ids.is_empty());
    assert!(cloud(&empty.article_ids).is_empty());
    assert!(titles(&db, Scope::Unread, "").is_empty());
    assert!(
        db.word_cloud(Scope::Unread, 200, 90, "en")
            .unwrap()
            .is_empty()
    );
    retained.unsubscribed().write(false);
    assert_eq!(cloud(&overview().article_ids), ["Topaz"]);
}

/// Synthetic terms with equal numbers of mentions distributed over different selections.
#[test]
fn word_cloud_rewards_article_and_feed_coverage_and_prominent_fields() {
    let db = Db::open_in_memory().unwrap();
    let first = "https://fixture.example/first";
    let second = "https://fixture.example/second";
    let f1 = db.add_feed(first, "First", None);
    let f2 = db.add_feed(second, "Second", None);
    let description = format!(
        "nebula zircon zircon garnet cobalt {}",
        "moraine ".repeat(120)
    );
    let mut lead = item("a", "quasar", &description, 100);
    lead.content_html = Some(
        r#"<p class="attributeonly">nebula olivine OLIVINE olivine <b>Équinoxe</b></p>"#.into(),
    );
    db.upsert_articles(f1, first, &[lead, item("b", "", "garnet", 100)]);
    db.upsert_articles(f2, second, &[item("c", "", "cobalt", 100)]);

    let words = db.word_cloud(Scope::All, 200, 50, "en").unwrap();
    let score = |word: &str| words.iter().find(|w| w.word == word).unwrap().score;
    // Two feeds > two articles in one feed > two mentions in one description > one.
    assert!(score("cobalt") > score("garnet"));
    assert!(score("garnet") > score("moraine"));
    assert!(score("moraine") > score("zircon"));
    assert!(score("zircon") > score("nebula"));
    // Titles and descriptions both beat a body-only mention, even a repeated one.
    assert!(score("quasar") > score("nebula"));
    assert!(score("nebula") >= 3 * score("olivine"));
    assert_eq!(score("Équinoxe"), score("olivine"));
    assert!(words.iter().all(|w| w.word != "attributeonly"));

    let one_feed = db.word_cloud(Scope::Feed(f1), 200, 1, "en").unwrap();
    assert_eq!(one_feed[0].word, "garnet");
    assert_eq!(
        db.word_cloud(Scope::All, 200, 1, "en").unwrap()[0].word,
        "cobalt"
    );
}

#[test]
fn cloud_availability_batches_the_full_intersection_across_both_indexes() {
    use daynews_db::dashboard::CloudWord;
    use std::collections::HashSet;
    let db = Db::open_in_memory().unwrap();
    let url = "https://synthetic.invalid/cloud";
    let feed = db.add_feed(url, "Synthetic cloud fixture", None);
    let mut ab = item("ab", "Alpha", "unrelated", 100);
    ab.author = Some("Béta".into());
    let mut ac = item("ac", "Alpha", "unrelated", 101);
    ac.content_html = Some("<p>Gamma</p>".into());
    db.upsert_articles(feed, url, &[ab, ac]);
    let candidates: Vec<_> = ["Alpha", "Beta", "Gamma", "Betamax"]
        .into_iter()
        .map(|w| CloudWord {
            word: w.into(),
            score: 1,
        })
        .collect();
    let check = |scope, selected: &[&str], expected: &[&str]| {
        let selected = selected.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let result = db
            .cloud_matches(scope, 200, &selected, &candidates)
            .unwrap();
        assert_eq!(
            result.available,
            expected
                .iter()
                .map(|s| (*s).to_owned())
                .collect::<HashSet<_>>()
        );
    };
    check(Scope::Feed(feed), &["bÉta"], &["Alpha", "Beta"]);
    check(Scope::All, &["Alpha"], &["Alpha", "Beta", "Gamma"]);
    check(Scope::All, &["alpha", "Beta"], &["Alpha", "Beta"]);
    check(Scope::All, &["Beta", "Gamma"], &[]);
    // Every pair now co-occurs, but no article contains all three.
    let other = "https://synthetic.invalid/another";
    let second = db.add_feed(other, "Other fixture", None);
    db.upsert_articles(second, other, &[item("bc", "Beta Gamma", "", 100)]);
    check(Scope::All, &["Beta", "Gamma"], &["Beta", "Gamma"]);
    check(Scope::Feed(feed), &["Beta", "Gamma"], &[]);
    db.set_read(daynews_db::article_id(url, "ab"), true)
        .unwrap();
    check(Scope::Unread, &["Alpha"], &["Alpha", "Gamma"]);
}

#[test]
fn deleting_a_feed_cascades_articles_bodies_and_the_index() {
    let db = Db::open_in_memory().unwrap();
    let url = "https://e.example/f";
    let f = db.add_feed(url, "E", None);
    db.upsert_articles(f, url, &[item("1", "Findme", "body", 100)]);
    assert_eq!(titles(&db, Scope::All, "Findme").len(), 1);
    assert!(db.body(article_id(url, "1")).is_some());

    db.delete_feed(f).unwrap();
    assert_eq!(db.count(Scope::All).get_untracked(), 0, "articles cascaded");
    assert_eq!(
        titles(&db, Scope::All, "Findme").len(),
        0,
        "no phantom FTS rows"
    );
    assert_eq!(
        db.container
            .table_count::<daynews_db::ArticleBody>()
            .unwrap(),
        0,
        "bodies cascaded too"
    );
}

#[test]
fn deleting_a_folder_keeps_its_feeds_outside_any_folder() {
    let db = Db::open_in_memory().unwrap();
    let tech = db.add_folder("Tech");
    let url = "https://a.example/f";
    let f = db.add_feed(url, "A", Some(tech));
    db.upsert_articles(f, url, &[item("1", "in folder", "x", 1)]);
    let _keep = db.add_feed("https://b.example/f", "B", None);

    db.delete_folder(tech).unwrap();
    assert!(
        db.container.get::<daynews_db::Folder>(tech).is_none(),
        "folder went"
    );
    let feed = db
        .container
        .get::<daynews_db::Feed>(f)
        .expect("feed stayed");
    assert!(feed.folder().peek().is_none(), "feed left the folder");
    assert_eq!(db.count(Scope::All).get_untracked(), 1, "articles stayed");
}

/// The schema itself nullifies, so the feeds survive in the file too, not only in the
/// container's cache: a reopen still finds them, outside any folder.
#[test]
fn a_deleted_folders_feeds_survive_a_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("news.db");
    let url = "https://a.example/f";
    let f = {
        let db = Db::open(&path).unwrap();
        let tech = db.add_folder("Tech");
        let f = db.add_feed(url, "A", Some(tech));
        db.upsert_articles(f, url, &[item("1", "in folder", "x", 1)]);
        db.delete_folder(tech).unwrap();
        db.container.save().unwrap();
        f
    };
    let db = Db::open(&path).unwrap();
    let feed = db
        .container
        .get::<daynews_db::Feed>(f)
        .expect("feed survived the reopen");
    assert!(feed.folder().peek().is_none());
    assert_eq!(db.count(Scope::All).get_untracked(), 1, "articles stayed");
}

/// The open-time backfills find their work through indexes (the body check through a partial
/// one), so a caught-up file answers "nothing left" without scanning articles or paging past
/// body HTML.
#[test]
fn backfill_checks_read_partial_indexes() {
    let db = Db::open_in_memory().unwrap();
    for (sql, index) in [
        (
            "EXPLAIN QUERY PLAN SELECT a.id, COALESCE(b.content_html, a.summary, '') FROM articles a \
             LEFT JOIN article_bodies b ON b.id = a.id WHERE a.word_count IS NULL LIMIT 128",
            "day_idx_articles_word_count",
        ),
        (
            "EXPLAIN QUERY PLAN SELECT id FROM article_bodies WHERE cloud_words IS NULL LIMIT 128",
            "article_bodies_cloud_words_missing",
        ),
    ] {
        let mut plan = String::new();
        db.container
            .try_with_connection(|conn| {
                conn.query(sql, &[], &mut |row| {
                    if let Ok(detail) = row.get(3).as_text() {
                        plan.push_str(detail);
                        plan.push('\n');
                    }
                })
            })
            .unwrap();
        assert!(plan.contains(index), "{index} not used:\n{plan}");
        assert!(
            plan.lines().all(|step| step.contains("USING")),
            "a table scan:\n{plan}"
        );
    }
}

#[test]
fn folders_rename_reorder_and_sort() {
    let db = Db::open_in_memory().unwrap();
    let news = db.add_folder("News");
    let tech = db.add_folder("Tech");
    assert_eq!(db.add_folder("News"), news, "same name, same folder");
    assert!(db.rename_folder(news, "World").unwrap());
    assert!(
        !db.rename_folder(news, "Tech").unwrap(),
        "names stay unique"
    );
    assert!(
        !db.rename_folder(news, "  ").unwrap(),
        "names are never empty"
    );
    // The renamed folder still holds the hash of "News": a new "News" is another folder.
    let again = db.add_folder("News");
    assert_ne!(again, news);
    assert_eq!(db.folder_named("World"), Some(news));

    db.move_folder(again, 0).unwrap();
    let order: Vec<u64> = db
        .container
        .query::<daynews_db::Folder>()
        .sort(daynews_db::Folder::position().asc())
        .try_collect()
        .unwrap()
        .into_iter()
        .map(|f| f.id)
        .collect();
    assert_eq!(order, [again, news, tech]);

    db.set_folder_sort(tech, daynews_db::FeedSort::Manual);
    let sort = db
        .container
        .get::<daynews_db::Folder>(tech)
        .unwrap()
        .sort()
        .peek();
    assert_eq!(
        daynews_db::FeedSort::from_key(&sort),
        daynews_db::FeedSort::Manual
    );
}

#[test]
fn feeds_join_folders_in_manual_order() {
    let db = Db::open_in_memory().unwrap();
    let tech = db.add_folder("Tech");
    let a = db.add_feed("https://a.example/f", "A", None);
    let b = db.add_feed("https://b.example/f", "B", None);
    let c = db.add_feed("https://c.example/f", "C", None);
    db.set_feed_folder(a, Some(tech), None).unwrap();
    db.set_feed_folder(b, Some(tech), None).unwrap();
    db.set_feed_folder(c, Some(tech), Some(a)).unwrap();
    let order = |db: &Db| -> Vec<u64> {
        db.container
            .query::<daynews_db::Feed>()
            .filter(daynews_db::Feed::folder().is(tech))
            .sort(daynews_db::Feed::collection_position().asc())
            .try_collect()
            .unwrap()
            .into_iter()
            .map(|f| f.id)
            .collect()
    };
    assert_eq!(order(&db), [c, a, b]);
    // Within its own folder the same call is a manual reorder.
    db.set_feed_folder(c, Some(tech), None).unwrap();
    assert_eq!(order(&db), [a, b, c]);
    db.set_feed_folder(a, None, None).unwrap();
    assert_eq!(order(&db), [b, c]);
    let stats = db.feed_stats().unwrap();
    assert!(!stats.contains_key(&a), "no articles, no figures");
}

#[test]
fn mark_all_read_respects_scope_and_is_reversible() {
    let db = Db::open_in_memory().unwrap();
    let (ua, ub) = ("https://a.example/f", "https://b.example/f");
    let f1 = db.add_feed(ua, "A", None);
    let f2 = db.add_feed(ub, "B", None);
    db.upsert_articles(f1, ua, &[item("1", "a1", "x", 1), item("2", "a2", "x", 2)]);
    db.upsert_articles(f2, ub, &[item("3", "b1", "x", 3)]);
    let unread = db.unread_count(Scope::All);
    assert_eq!(unread.get_untracked(), 3);

    assert_eq!(db.set_read_all(Scope::Feed(f1), true).unwrap(), 2);
    assert_eq!(unread.get_untracked(), 1, "only feed A was marked");
    assert_eq!(db.unread_count(Scope::Feed(f2)).get_untracked(), 1);
    assert_eq!(db.unread_count(Scope::Feed(f1)).get_untracked(), 0);

    db.set_read_all(Scope::All, true).unwrap();
    assert_eq!(unread.get_untracked(), 0);
    db.set_read_all(Scope::All, false).unwrap();
    assert_eq!(unread.get_untracked(), 3, "unread-all is reversible");
}

#[test]
fn folders_scope_the_timeline_through_the_relation() {
    let db = Db::open_in_memory().unwrap();
    let tech = db.add_folder("Tech");
    let url = "https://a.example/f";
    let f1 = db.add_feed(url, "A", Some(tech));
    let _f2 = db.add_feed("https://b.example/f", "B", None);
    db.upsert_articles(f1, url, &[item("1", "in folder", "x", 1)]);

    assert_eq!(titles(&db, Scope::Folder(tech), ""), ["in folder"]);
    db.set_read_all(Scope::Folder(tech), true).unwrap();
    assert_eq!(db.unread_count(Scope::All).get_untracked(), 0);
}

#[test]
fn tags_cross_articles_and_scope_the_timeline() {
    let db = Db::open_in_memory().unwrap();
    let url = "https://e.example/f";
    let f = db.add_feed(url, "E", None);
    db.upsert_articles(
        f,
        url,
        &[item("1", "Tagged", "x", 100), item("2", "Plain", "y", 200)],
    );
    let keep = db.add_tag("keep");
    let a1 = article_id(url, "1");

    db.set_tagged(a1, keep, true);
    assert_eq!(titles(&db, Scope::Tag(keep), ""), ["Tagged"]);
    assert_eq!(db.count(Scope::Tag(keep)).get_untracked(), 1);

    db.set_tagged(a1, keep, false);
    assert_eq!(db.count(Scope::Tag(keep)).get_untracked(), 0);
    // The tag itself survives an untag; deleting the article drops the membership.
    db.set_tagged(a1, keep, true);
    db.delete_feed(f).unwrap();
    assert_eq!(db.count(Scope::Tag(keep)).get_untracked(), 0);
    assert!(db.container.get::<daynews_db::Tag>(keep).is_some());
}

#[test]
fn deleting_a_tag_removes_its_memberships_and_preserves_the_articles() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tags.db");
    let db = Db::open(&path).unwrap();
    let url = "https://fixture.example/tag-deletion";
    let feed = db.add_feed(url, "Fixture", None);
    db.upsert_articles(
        feed,
        url,
        &[item("a", "A", "one", 1), item("b", "B", "two", 2)],
    );
    let a = article_id(url, "a");
    let b = article_id(url, "b");
    let removed = db.add_tag("Removed");
    let kept = db.add_tag("Kept");
    db.set_tagged(a, removed, true);
    db.container.save().unwrap();
    db.set_tagged(b, removed, true);
    db.set_tagged(b, kept, true);

    db.delete_tag(removed).unwrap();
    assert!(db.container.get::<daynews_db::Tag>(removed).is_none());
    db.container.save().unwrap();
    drop(db);
    let db = Db::open(&path).unwrap();
    assert!(db.container.get::<daynews_db::Tag>(removed).is_none());
    assert_eq!(titles(&db, Scope::Tag(kept), ""), ["B"]);
    assert_eq!(titles(&db, Scope::Feed(feed), ""), ["B", "A"]);
    assert!(db.body(a).is_some() && db.body(b).is_some());
    // A tag recreated with this name has the same ID. Old links must stay gone.
    assert_eq!(db.add_tag("Removed"), removed);
    assert!(titles(&db, Scope::Tag(removed), "").is_empty());
    db.delete_tag(removed).unwrap();
}

#[test]
fn retention_prunes_old_read_articles_but_never_starred_or_tagged() {
    let db = Db::open_in_memory().unwrap();
    let url = "https://e.example/f";
    let f = db.add_feed(url, "E", None);
    let old = daynews_db::start_of_today() - 400 * 86_400;
    let items = vec![
        item("old-read", "Old read", "x", old),
        item("old-starred", "Old starred", "x", old),
        item("old-tagged", "Old tagged", "x", old),
        item("old-unread", "Old unread", "x", old),
        item("fresh", "Fresh", "x", daynews_db::start_of_today()),
    ];
    // Import old history now: a recent local arrival must not restart retention.
    db.upsert_articles(f, url, &items);
    db.set_read(article_id(url, "old-read"), true).unwrap();
    db.set_read(article_id(url, "old-starred"), true).unwrap();
    db.set_read(article_id(url, "old-tagged"), true).unwrap();
    db.set_starred(article_id(url, "old-starred"), true);
    let keep = db.add_tag("keep");
    db.set_tagged(article_id(url, "old-tagged"), keep, true);

    assert_eq!(
        db.prune_older_than(90),
        1,
        "only the old READ plain article"
    );
    let left = titles(&db, Scope::All, "");
    assert!(left.contains(&"Old starred".to_string()));
    assert!(left.contains(&"Old tagged".to_string()));
    assert!(
        left.contains(&"Old unread".to_string()),
        "unread is never pruned"
    );
    assert!(left.contains(&"Fresh".to_string()));
    assert!(!left.contains(&"Old read".to_string()));
}

#[test]
fn shortening_retention_prunes_recently_imported_history_and_updates_counts() {
    let db = Db::open_in_memory().unwrap();
    let url = "https://e.example/retention";
    let f = db.add_feed(url, "Retention fixture", None);
    let today = daynews_db::start_of_today();
    let mut undated = item("undated", "Undated", "x", today);
    undated.published = None;
    db.upsert_articles(
        f,
        url,
        &[
            item("history", "History", "x", today - 60 * 86_400),
            undated,
        ],
    );
    db.set_read_all(Scope::All, true).unwrap();
    let count = db.count(Scope::All);
    assert_eq!(count.get(), 2);
    assert_eq!(db.prune_older_than(0), 0, "Keep Forever");
    assert_eq!(db.prune_older_than(90), 0);
    assert_eq!(db.prune_older_than(30), 1);
    assert_eq!(count.get(), 1, "live badges must reflect cleanup");
    assert_eq!(titles(&db, Scope::All, ""), vec!["Undated"]);
    assert!(
        db.container
            .get::<daynews_db::ArticleBody>(article_id(url, "history"))
            .is_none()
    );
    assert_eq!(db.prune_older_than(30), 0, "repeated cleanup is idempotent");
}

#[test]
fn undated_items_sort_by_first_seen_not_the_epoch() {
    let db = Db::open_in_memory().unwrap();
    let url = "https://e.example/f";
    let f = db.add_feed(url, "E", None);
    let mut undated = item("u", "No date", "x", 0);
    undated.published = None;
    db.upsert_articles(f, url, &[undated]);
    let id = db.timeline(Scope::All, "", 10).first().unwrap();
    let _ = db.container.get::<Article>(id);
    let published = db
        .container
        .cache::<Article>()
        .with_untracked(|k| k.get(id.handle()).map(|a| a.published_at).unwrap_or(0));
    assert!(
        published > 1_600_000_000,
        "undated item got a sensible time, got {published}"
    );
}

#[test]
fn reopening_retries_legacy_transport_failures_without_resetting_identity_or_server_backoff() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let db = Db::open(&path).unwrap();
    let url = "http://fixture.invalid/rss";
    let id = db.add_feed(url, "Synthetic feed", None);
    let later = db.add_feed("https://later.invalid/rss", "Delayed", None);
    let now = daynews_db::now_unix();
    db.set_feed_error(id, "network error: Io(App Transport Security policy)");
    db.set_feed_retry_after(later, Some(now + 4000));
    db.set_feed_error(later, "network error: Dns");
    db.container.save().unwrap();
    drop(db);
    let db = Db::open(&path).unwrap();
    assert_eq!(db.due_feeds(now).unwrap(), [(id, url.to_owned())]);
    assert_eq!(db.due_feeds(now + 4000).unwrap().len(), 2);
    db.set_feed_error(id, "http.dns");
    db.container.save().unwrap();
    drop(db);
    assert!(Db::open(&path).unwrap().due_feeds(now).unwrap().is_empty());
}

#[test]
fn feed_errors_are_recorded_and_cleared_by_a_good_refresh() {
    let db = Db::open_in_memory().unwrap();
    let url = "https://e.example/f";
    let f = db.add_feed(url, "E", None);
    db.set_feed_error(f, "HTTP 404");
    use day_reactive::Binding;
    let feed = db.container.get::<daynews_db::Feed>(f).unwrap();
    assert_eq!(feed.last_error().peek().as_deref(), Some("HTTP 404"));

    db.update_feed_metadata(f, Some("Recovered"), None, None, None);
    assert_eq!(feed.last_error().peek(), None);
    assert_eq!(feed.title().peek(), "Recovered");
    // An empty <title> must not blank a named subscription.
    db.update_feed_metadata(f, Some("   "), None, None, None);
    assert_eq!(feed.title().peek(), "Recovered");
}

#[test]
fn undo_restores_an_unsubscribed_feeds_whole_subtree() {
    let db = Db::open_in_memory().unwrap();
    let stack = db.container.undo(100);
    let url = "https://e.example/f";
    let f = db.add_feed(url, "E", None);
    db.upsert_articles(f, url, &[item("1", "Kept by undo", "body text", 100)]);
    // A turn boundary seals the setup into its own undo unit, as the app's turns do.
    day_reactive::flush_sync();
    assert_eq!(db.count(Scope::All).get_untracked(), 1);

    db.delete_feed(f).unwrap();
    day_reactive::flush_sync();
    assert_eq!(db.count(Scope::All).get_untracked(), 0);

    assert!(stack.undo());
    assert_eq!(
        db.count(Scope::All).get_untracked(),
        1,
        "the article came back"
    );
    assert!(
        db.container.get::<daynews_db::Feed>(f).is_some(),
        "the feed came back"
    );
    assert!(
        db.body(article_id(url, "1")).is_some(),
        "and the BODY row came back with it"
    );
    assert_eq!(titles(&db, Scope::All, "body"), ["Kept by undo"]);
}

#[test]
fn conditional_check_persists_validators_without_changing_articles() {
    let root = std::env::temp_dir().join(format!("day-news-validators-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("store.db");
    let url = "https://fixture.example/conditional";
    let f;
    {
        let db = Db::open(&file).unwrap();
        f = db.add_feed(url, "Fixture", None);
        db.upsert_articles(
            f,
            url,
            &[item("one", "Fixture article", "Original body", 100)],
        );
        db.set_feed_body_hash(f, Some("synthetic-fingerprint".into()));
        db.set_read(article_id(url, "one"), true).unwrap();
        db.set_starred(article_id(url, "one"), true);
        db.feed_checked(
            f,
            Some("W/\"revision-1\"".into()),
            Some("Wed, 30 Sep 2026 10:00:00 GMT".into()),
        );
        db.container.save().unwrap();
    }
    {
        let db = Db::open(&file).unwrap();
        assert_eq!(
            db.feed_cache(f).unwrap().body_hash.as_deref(),
            Some("synthetic-fingerprint")
        );
        let validators = db.feed_validators(f).unwrap();
        assert_eq!(validators.0.as_deref(), Some("W/\"revision-1\""));
        db.set_feed_error(f, "synthetic failure");
        db.feed_checked(f, validators.0, validators.1);
        assert_eq!(db.count(Scope::All).get_untracked(), 1);
        assert_eq!(db.unread_count(Scope::All).get_untracked(), 0);
        assert_eq!(db.count(Scope::Starred).get_untracked(), 1);
        assert_eq!(
            db.body(article_id(url, "one")).as_deref(),
            Some("<p>Original body</p>")
        );
        assert!(
            db.container
                .get::<daynews_db::Feed>(f)
                .unwrap()
                .last_error()
                .peek()
                .is_none()
        );
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn identical_metadata_does_not_emit_redundant_field_writes() {
    let db = Db::open_in_memory().unwrap();
    let f = db.add_feed("https://fixture.example/no-op", "Fixture", None);
    db.update_feed_metadata(
        f,
        Some("Fixture"),
        Some("https://fixture.example"),
        None,
        None,
    );
    db.feed_checked(f, Some("\"tag\"".into()), None);
    db.set_feed_body_hash(f, Some("synthetic-hash".into()));
    db.container.save().unwrap();
    let (_, changes) = day_model::record_changes(|| {
        db.update_feed_metadata(
            f,
            Some("Fixture"),
            Some("https://fixture.example"),
            None,
            None,
        );
        db.feed_checked(f, Some("\"tag\"".into()), None);
        db.set_feed_body_hash(f, Some("synthetic-hash".into()));
    });
    // The timestamp may cross a second boundary; every other field must stay quiet.
    assert!(
        changes
            .iter()
            .all(|change| matches!(change.label, "last_fetched_at" | "next_poll_at"))
    );
}

#[test]
fn duplicate_feed_entries_are_inserted_once() {
    let db = Db::open_in_memory().unwrap();
    let url = "https://fixture.example/duplicates";
    let f = db.add_feed(url, "Fixture", None);
    assert_eq!(db.try_upsert_articles(f, url, &[]).unwrap(), 0);
    let items = [
        item("same", "First fixture", "first", 100),
        item("same", "Second fixture", "second", 200),
    ];
    assert_eq!(db.try_upsert_articles(f, url, &items).unwrap(), 1);
    assert_eq!(
        db.body(article_id(url, "same")).as_deref(),
        Some("<p>first</p>")
    );
}

#[test]
fn retry_deadline_survives_reopen_and_success_clears_it() {
    let root = std::env::temp_dir().join(format!("day-news-retry-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("store.db");
    let id;
    {
        let db = Db::open(&file).unwrap();
        id = db.add_feed("https://fixture.example/busy", "Fixture", None);
        db.set_feed_retry_after(id, Some(2_000_000_000));
        db.container.save().unwrap();
    }
    {
        let db = Db::open(&file).unwrap();
        assert_eq!(db.feed_cache(id).unwrap().retry_after, Some(2_000_000_000));
        db.feed_checked(id, None, None);
        assert_eq!(db.feed_cache(id).unwrap().retry_after, None);
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn adaptive_due_times_priority_and_failure_backoff_are_durable() {
    let db = Db::open_in_memory().unwrap();
    let now = daynews_time::now_unix();
    let fast = db.add_feed("https://fixture.example/fast", "Fast", None);
    let slow = db.add_feed("https://fixture.example/monthly", "Monthly", None);
    db.record_publications(fast, (0..12).map(|i| now - i * 4 * 3600));
    db.record_publications(slow, (0..12).map(|i| now - i * 30 * 86400));
    db.feed_checked(fast, None, None);
    db.feed_checked(slow, None, None);
    let fast_due = db
        .container
        .get::<daynews_db::Feed>(fast)
        .unwrap()
        .next_poll_at()
        .peek()
        .unwrap();
    let slow_due = db
        .container
        .get::<daynews_db::Feed>(slow)
        .unwrap()
        .next_poll_at()
        .peek()
        .unwrap();
    assert!((1800..=1802).contains(&(fast_due - now)));
    assert!((86400..=86402).contains(&(slow_due - now)));
    assert!(db.due_feeds(now).unwrap().is_empty());
    assert_eq!(
        db.due_feeds(fast_due)
            .unwrap()
            .iter()
            .map(|f| f.0)
            .collect::<Vec<_>>(),
        vec![fast]
    );
    db.move_feed(slow, 0).unwrap();
    assert_eq!(
        db.due_feeds(slow_due)
            .unwrap()
            .iter()
            .map(|f| f.0)
            .collect::<Vec<_>>(),
        vec![slow, fast]
    );
    db.set_feed_error(fast, "synthetic failure");
    let row = db.container.get::<daynews_db::Feed>(fast).unwrap();
    assert_eq!(row.poll_failures().peek(), 1);
    assert!(row.next_poll_at().peek().unwrap() >= now + 3600);
    db.feed_checked(fast, None, None);
    assert_eq!(row.poll_failures().peek(), 0);

    db.set_feed_error(fast, "http.dns");
    let retry = row.next_poll_at().peek().unwrap();
    assert!((60..=62).contains(&(retry - now)));
    assert!(db.due_feeds(retry - 1).unwrap().is_empty());
    assert_eq!(db.due_feeds(retry).unwrap()[0].0, fast);
    for _ in 0..8 {
        db.set_feed_error(fast, "http.dns");
    }
    assert!((900..=902).contains(&(row.next_poll_at().peek().unwrap() - now)));
    db.set_feed_retry_after(fast, Some(now + 4000));
    db.set_feed_error(fast, "http.dns");
    assert_eq!(row.next_poll_at().peek(), Some(now + 4000));
    db.feed_checked(fast, None, None);
    assert_eq!(row.poll_failures().peek(), 0);
    assert_eq!(row.last_error().peek(), None);
}

#[test]
fn adaptive_history_and_reordered_priority_survive_reopen() {
    let root = std::env::temp_dir().join(format!("daynews-polling-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("store.db");
    let (fast, slow);
    {
        let db = Db::open(&file).unwrap();
        fast = db.add_feed("https://fixture.example/persist-fast", "Fast", None);
        slow = db.add_feed("https://fixture.example/persist-slow", "Slow", None);
        assert!(db.feed_cache(fast).unwrap().needs_publication_sample);
        db.record_publications(fast, [daynews_time::now_unix()]);
        db.record_publications(slow, []);
        db.feed_checked(fast, Some("fixture-etag".into()), None);
        db.feed_checked(slow, None, None);
        db.move_feed(slow, 0).unwrap();
        db.container.save().unwrap();
    }
    {
        let db = Db::open(&file).unwrap();
        assert!(!db.feed_cache(fast).unwrap().needs_publication_sample);
        assert!(!db.feed_cache(slow).unwrap().needs_publication_sample);
        assert_eq!(
            db.feed_cache(fast).unwrap().etag.as_deref(),
            Some("fixture-etag")
        );
        assert!(db.due_feeds(daynews_time::now_unix()).unwrap().is_empty());
        assert_eq!(
            db.due_feeds(i64::MAX)
                .unwrap()
                .iter()
                .map(|f| f.0)
                .collect::<Vec<_>>(),
            vec![slow, fast]
        );
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn dashboards_measure_full_scopes_and_reuse_article_metrics_on_feed_checks() {
    use daynews_db::dashboard::DashboardCache;
    let db = Db::open_in_memory().unwrap();
    let now = daynews_time::now_unix();
    let url = "https://fixture.example/dashboard";
    let feed = db.add_feed(url, "Dashboard fixture", None);
    let other = db.add_feed("https://fixture.example/other", "Other fixture", None);
    db.upsert_articles(
        feed,
        url,
        &[
            item("one", "Short story", "one two three", now),
            item(
                "two",
                "Longer story",
                &"fixture word ".repeat(200),
                now - 86400 * 9,
            ),
        ],
    );
    db.upsert_articles(
        other,
        "https://fixture.example/other",
        &[item("three", "Other story", "hello fixture", now)],
    );
    db.set_starred(article_id(url, "one"), true);
    let mut cache = DashboardCache::default();
    let first = db
        .dashboard_cached(Scope::Feed(feed), now, &mut cache)
        .unwrap();
    assert_eq!(first.feed_id, Some(feed));
    assert_eq!(first.total, 2);
    assert_eq!(first.words, 403);
    assert_eq!(first.authors, 1);
    assert_eq!(first.publishers, [feed].into_iter().collect());
    db.record_publications(feed, [now - 60, now - 86400 * 9]);
    db.feed_checked(feed, None, None);
    let checked = db
        .dashboard_cached(Scope::Feed(feed), now, &mut cache)
        .unwrap();
    assert_eq!(checked.words, first.words);
    assert!(checked.feeds[0].next.is_some());
    db.set_read(article_id(url, "one"), true).unwrap();
    let read = db
        .dashboard_cached(Scope::Feed(feed), now, &mut cache)
        .unwrap();
    assert_eq!(
        read.unread, 1,
        "cached aggregates invalidate on an article edit"
    );
    assert_eq!(db.dashboard(Scope::Unread, now).unwrap().total, 2);
    assert_eq!(db.dashboard(Scope::Starred, now).unwrap().total, 1);
    assert_eq!(db.dashboard(Scope::Today, now).unwrap().total, 2);
    assert_eq!(db.dashboard(Scope::All, now).unwrap().total, 3);
    let tag = db.add_tag("Fixture dashboard tag");
    db.set_tagged(article_id(url, "one"), tag, true);
    db.set_tagged(
        article_id("https://fixture.example/other", "three"),
        tag,
        true,
    );
    let tagged = db.dashboard(Scope::Tag(tag), now).unwrap();
    assert_eq!(tagged.total, 2);
    assert_eq!(tagged.words, 5);
    assert_eq!(tagged.publishers, [feed, other].into_iter().collect());
    db.set_tagged(article_id(url, "one"), tag, false);
    assert_eq!(db.dashboard(Scope::Tag(tag), now).unwrap().total, 1);
}

#[test]
fn dashboard_word_migrations_fill_missing_article_and_body_metrics() {
    use daynews_db::{ArticleBody, ArticleBodyFields};
    let root = std::env::temp_dir().join(format!(
        "daynews-dashboard-migration-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("store.db");
    let id;
    {
        let db = Db::open(&path).unwrap();
        let url = "https://fixture.example/migration";
        let feed = db.add_feed(url, "Fixture", None);
        let mut entry = item("one", "Fixture", "", 100);
        entry.content_html = Some("<p>Three pyrite crystals.</p>".into());
        db.upsert_articles(feed, url, &[entry]);
        id = article_id(url, "one");
        db.container
            .get::<Article>(id)
            .unwrap()
            .word_count()
            .write(None);
        db.container
            .get::<ArticleBody>(id)
            .unwrap()
            .cloud_words()
            .write(None);
        db.container.save().unwrap();
    }
    {
        let db = Db::open(&path).unwrap();
        assert_eq!(
            db.container.get::<Article>(id).unwrap().word_count().peek(),
            Some(3)
        );
        assert_eq!(db.dashboard(Scope::All, 200).unwrap().words, 3);
        let cloud = db.word_cloud(Scope::All, 200, 50, "en").unwrap();
        assert!(cloud.iter().any(|w| w.word == "pyrite"));
    }
    {
        let db = Db::open(&path).unwrap();
        assert_eq!(
            db.container.get::<Article>(id).unwrap().word_count().peek(),
            Some(3)
        );
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn feed_stats_and_link_matches_summarize_each_feed() {
    let db = Db::open_in_memory().unwrap();
    let (ua, ub) = ("https://a.example/f", "https://b.example/f");
    let f1 = db.add_feed(ua, "A", None);
    let f2 = db.add_feed(ub, "B", None);
    db.upsert_articles(
        f1,
        ua,
        &[item("1", "a1", "x", 10), item("2", "a2", "x", 30)],
    );
    db.upsert_articles(f1, ua, &[item("3", "a3", "x", 20)]);
    db.upsert_articles(f2, ub, &[item("4", "b1", "x", 5)]);
    db.set_read(article_id(ua, "1"), true).unwrap();
    let stats = db.feed_stats().unwrap();
    let figures = |id: u64| {
        let s = &stats[&id];
        (s.unread, s.total, s.newest)
    };
    assert_eq!(figures(f1), (2, 3, Some(30)));
    assert_eq!(figures(f2), (1, 1, Some(5)));

    let links = [
        "https://e.example/1".to_string(),
        "https://e.example/3".to_string(),
        "https://e.example/4".to_string(),
        String::new(),
    ];
    assert_eq!(db.feeds_with_links(&links).unwrap(), [(f1, 2), (f2, 1)]);
    assert_eq!(db.feeds_with_links(&[]).unwrap(), []);
}
