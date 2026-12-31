//! What an answer says about the pages that were found.

use std::collections::BTreeSet;

use anyhow::{Context as _, Result};
use axum::http::Method;
use serde_json::json;
use zettel_api::{
    ApiErrorCode, Edge, IndexState, PathStep, SearchCertainty, SearchCoverage, SearchHit,
    SearchReason, SearchResponse, SpaceId,
};
use zettel_test_support::fixtures::TagWorld;

use super::{Library, filtered, query, shown, titles, with};

fn only(answer: &SearchResponse) -> Result<&SearchHit> {
    assert_eq!(answer.items.len(), 1, "{answer:?}");
    answer.items.first().context("nothing found")
}

#[tokio::test]
async fn a_result_says_where_the_page_is_what_was_found_and_how() -> Result<()> {
    let library = Library::new().await?;
    let below = zettel_api::ParentRef::Page {
        page_id: library.pages.root,
    };
    let lines = [
        "Cut back in autumn.",
        "The Quince tree needs pruning in February, and quinces are ripe in October.",
    ];
    let page = library.page(below, "Garden", &lines).await?;
    let answer = library.search(library.member(), &query("quince")).await?;
    assert_eq!((answer.index, answer.next), (IndexState::Ready, None));
    assert_eq!(answer.read_as, []);
    let hit = only(&answer)?;
    assert_eq!(hit.id, page);
    let slug = &library.world.a.slug;
    let url = format!("http://localhost:8080/w/{slug}/p/{}", page.0.simple());
    assert_eq!(hit.url, url);
    let steps: Vec<_> = hit
        .path
        .iter()
        .map(|step| match step {
            PathStep::Space { name } => name.as_str(),
            PathStep::Page { title } => title.as_str(),
            PathStep::Hidden => "?",
        })
        .collect();
    assert_eq!(steps, ["General", "Plan"]);
    assert_eq!(shown(&hit.title_parts), ("Garden".to_owned(), vec![]));
    let snippet = hit.snippet.as_ref().context("no snippet")?;
    let (text, marked) = shown(&snippet.parts);
    assert_eq!(text, lines.join("\n"));
    assert_eq!(marked, ["Quince", "quinces"]);
    assert_eq!((snippet.start, snippet.end), (Edge::Whole, Edge::Whole));
    assert_eq!(hit.reason, SearchReason::AsTyped);
    assert_eq!(hit.certainty, SearchCertainty::Complete);
    assert_eq!(
        (hit.coverage, &hit.found_as),
        (SearchCoverage::Whole, &None)
    );

    // In the title only.
    let answer = library.search(library.member(), &query("gard")).await?;
    let hit = only(&answer)?;
    assert_eq!(
        shown(&hit.title_parts),
        ("Garden".to_owned(), vec!["Garden"])
    );
    assert_eq!(hit.snippet, None);
    library.close().await
}

/// What stands for a typed word is marked, and not only the word itself.
#[tokio::test]
async fn whatever_a_page_was_found_by_is_marked() -> Result<()> {
    let library = Library::new().await?;
    let top = library.pages.team.top();
    let lines = ["Whoever is abroad on 2026-12-24 tells the secretary."];
    let page = library.page(top, "Annual leave rules", &lines).await?;
    let names = json!({ "other_names": ["Vacation", "Días libres"] });
    let at = format!("/pages/{}", page.0);
    let owner = &library.world.a.owner;
    library.act(owner, Method::PATCH, &at, names).await?;

    let find = async |text: &str| {
        let answer = library.search(library.member(), &query(text)).await?;
        let hit = answer.items.first().context("nothing found")?.clone();
        assert_eq!(hit.id, page, "{text}: {answer:?}");
        anyhow::Ok((hit, answer.read_as))
    };
    let (hit, read_as) = find("secretery").await?;
    assert_eq!(hit.reason, SearchReason::Respelled);
    assert_eq!(hit.certainty, SearchCertainty::Guessed);
    let snippet = hit.snippet.context("no snippet")?;
    assert_eq!(shown(&snippet.parts).1, ["secretary"]);
    let [read] = read_as.as_slice() else {
        anyhow::bail!("{read_as:?}");
    };
    assert_eq!(
        (read.typed.as_str(), &read.words),
        ("secretery", &vec!["secretary".to_owned()])
    );

    let (hit, read_as) = find("24 December 2026").await?;
    let snippet = hit.snippet.context("no snippet")?;
    assert_eq!(shown(&snippet.parts).1, ["2026-12-24"]);
    assert_eq!((hit.reason, read_as), (SearchReason::AsTyped, vec![]));

    let (hit, _) = find("dias").await?;
    let name = hit.found_as.context("no other name")?;
    assert_eq!(shown(&name), ("Días libres".to_owned(), vec!["Días"]));
    assert_eq!(shown(&hit.title_parts).1, Vec::<&str>::new());

    // A word that is nowhere, as it was typed.
    let (hit, _) = find("annual rules Übermut,").await?;
    let words = vec!["Übermut".to_owned()];
    assert_eq!(hit.reason, SearchReason::Without { words });
    assert_eq!(hit.certainty, SearchCertainty::Guessed);
    library.close().await
}

#[tokio::test]
async fn parts_follow_each_other_without_a_gap_and_without_repeating() -> Result<()> {
    let library = Library::new().await?;
    let top = library.pages.team.top();
    for number in 0..47 {
        let title = format!("Soup {number}");
        // Different lengths, so that they do not all fit equally well.
        let text = "with salt ".repeat(number % 7);
        library
            .page(top, &title, &[&format!("Soup {text}")])
            .await?;
    }
    library
        .db
        .run(
            "UPDATE pages p SET updated_at = now() - make_interval(hours => n.number::int % 5),
                    created_at = now() - make_interval(hours => n.number::int)
               FROM (SELECT id, row_number() OVER (ORDER BY id) AS number FROM pages) n
              WHERE n.id = p.id AND p.title LIKE 'Soup%'",
            &[],
        )
        .await?;
    let sorts = [
        "best",
        "edited_newest",
        "edited_oldest",
        "created_newest",
        "created_oldest",
    ];
    for (text, sort) in sorts.iter().flat_map(|sort| [("soup", sort), ("", sort)]) {
        let search = with(query(text), &json!({ "sort": sort }));
        let mut found = Vec::new();
        let mut sizes = Vec::new();
        let mut after = None;
        loop {
            let place = after.map_or_else(|| json!({}), |after| json!({ "after": after }));
            let part = with(search.clone(), &place);
            let part = library.search(library.member(), &part).await?;
            sizes.push(part.items.len());
            found.extend(part.items);
            after = part.next;
            if after.is_none() {
                break;
            }
        }
        let count = if text.is_empty() { 47 + 6 } else { 47 };
        let ids: BTreeSet<_> = found.iter().map(|page| page.id).collect();
        assert_eq!(
            (found.len(), ids.len()),
            (count, count),
            "{text:?} {sort} {sizes:?}"
        );
        assert_eq!(sizes, [20, 20, count - 40]);
        let is_sorted = match *sort {
            "edited_newest" => found.is_sorted_by_key(|page| std::cmp::Reverse(page.updated_at)),
            "edited_oldest" => found.is_sorted_by_key(|page| page.updated_at),
            _ => true,
        };
        assert!(is_sorted, "{sort}");
    }
    library.close().await
}

#[tokio::test]
async fn filters_narrow_what_is_found_and_list_pages_without_words() -> Result<()> {
    let library = Library::new().await?;
    let (p, a) = (&library.pages, &library.world.a);
    let tags = TagWorld::create(&library.db, a, p).await?;
    let member = library.member();
    let sorted = |mut titles: Vec<String>| {
        titles.sort_unstable();
        titles
    };
    for (text, filters, expected) in [
        (
            "",
            json!({ "tag_ids": [tags.read_me] }),
            vec!["Budget", "Notes for Gus"],
        ),
        (
            "notes",
            json!({ "tags": ["READ ME"] }),
            vec!["Notes for Gus"],
        ),
        // By its name or by its id, it is one of the tags.
        (
            "",
            json!({ "tags": ["Read me"], "tag_ids": [tags.personnel] }),
            vec!["Budget", "Notes for Gus", "Salaries"],
        ),
        (
            "",
            json!({ "below_page_ids": [p.root], "tag_ids": [tags.personnel] }),
            vec!["Salaries"],
        ),
        ("", json!({ "created_by_ids": [member.id] }), vec!["Diary"]),
        ("", json!({ "created_by": ["me"] }), vec!["Diary"]),
        ("", json!({ "created_by": ["Member-A"] }), vec!["Diary"]),
        // Both lists are one.
        (
            "diary",
            json!({ "created_by": [a.admin.email], "created_by_ids": [member.id] }),
            vec!["Diary"],
        ),
        (
            "",
            json!({ "created_by_ids": [member.id], "below_page_ids": [p.root] }),
            vec![],
        ),
        // The member reads one page there, and not the space.
        ("", json!({ "space_ids": [p.closed.id] }), vec![]),
        (
            "plan",
            json!({ "edited_from": "2020-01-01", "title_only": true }),
            vec!["Plan"],
        ),
        ("plan", json!({ "edited_to": "2020-12-31" }), vec![]),
        (
            "",
            json!({ "created_from": "2020-01-01", "created_to": "2020-12-31" }),
            vec![],
        ),
    ] {
        let found = library.titles(member, &filtered(text, &filters)).await?;
        assert_eq!(sorted(found), expected, "{text:?} {filters}");
    }
    let wrong = with(
        query("x"),
        &json!({ "after": format!("02{}", "0".repeat(64)) }),
    );
    let no_tag = filtered("", &json!({ "tags": ["Nowhere"] }));
    let backwards = json!({ "edited_from": "2026-01-02", "edited_to": "2026-01-01" });
    // Nobody is called that, and whoever has it in their name is listed.
    let nobody = library
        .ask(member, &filtered("", &json!({ "created_by": ["admin"] })))
        .await?;
    assert_eq!(nobody.refused_as()?, (404, ApiErrorCode::NotFound));
    let error = nobody.error()?;
    assert_eq!(error.field.as_deref(), Some("created_by"));
    assert!(error.message.contains(&a.admin.email), "{error:?}");
    // What was sent before is not left out without a word.
    let old = json!({ "filters": [{ "filter": "title_only" }] });
    for (search, field) in [
        (wrong, "after"),
        (no_tag, "tags"),
        (filtered("", &backwards), "edited_from"),
        (filtered("", &old), "filters"),
    ] {
        let refused = library.ask(member, &search).await?;
        assert_eq!(refused.refused_as()?, (400, ApiErrorCode::BadRequest));
        assert_eq!(refused.error()?.field.as_deref(), Some(field), "{search}");
    }
    library.close().await
}

/// Somebody who is told to look "in General" searches for that. It is no page, so the answer names the space.
#[tokio::test]
async fn a_space_is_named_beside_the_pages_if_its_name_was_searched_for() -> Result<()> {
    let library = Library::new().await?;
    let (member, team) = (library.member(), library.pages.team.id);
    let spaces = async |who, search: serde_json::Value| -> Result<Vec<SpaceId>> {
        let found = library.search(who, &search).await?.spaces;
        Ok(found.into_iter().map(|space| space.id).collect())
    };
    let typed = |text: &str| with(query(text), &json!({ "typing": "complete" }));
    let by_title = with(typed("general"), &json!({ "title_only": true }));
    for search in [typed("general"), typed("Genaral"), by_title] {
        assert_eq!(spaces(member, search.clone()).await?, [team], "{search}");
    }
    // Neither for whoever cannot open it, nor while somebody types, nor for a search that is limited to something.
    assert_eq!(spaces(&library.world.a.guest, typed("general")).await?, []);
    for limits in [
        json!({ "typing": "in_progress" }),
        json!({ "space_ids": [team] }),
        json!({ "created_by": ["me"] }),
        json!({ "text": "" }),
        json!({ "text": "soup" }),
    ] {
        let search = with(typed("general"), &limits);
        assert_eq!(spaces(member, search).await?, [], "{limits}");
    }
    // An answer without any has no word of them.
    let without = library.ask(member, &typed("soup")).await?;
    let without: serde_json::Value = without.json()?;
    assert!(without.get("spaces").is_none(), "{without}");
    library.close().await
}

/// Far down in a page longer than what a snippet is made from.
#[tokio::test]
async fn a_word_far_down_in_a_long_page_is_shown() -> Result<()> {
    let library = Library::new().await?;
    let filling = "nothing of interest stands here ".repeat(20);
    let mut lines = vec![filling.as_str(); 300];
    lines.push("Then the lighthouse keeper came home.");
    lines.extend([filling.as_str(); 10]);
    library
        .page(library.pages.team.top(), "Novel", &lines)
        .await?;
    let answer = library
        .search(library.member(), &query("lighthouse"))
        .await?;
    let snippet = only(&answer)?.snippet.as_ref().context("no snippet")?;
    assert_eq!(shown(&snippet.parts).1, ["lighthouse"]);
    assert_eq!((snippet.start, snippet.end), (Edge::Cut, Edge::Cut));
    assert_eq!(titles(&answer), ["Novel"]);
    library.close().await
}

/// Whoever wants fewer gets the first ones, and the rest afterwards. The pages are not equally good: two searches that
/// begin in two different seconds can say otherwise which of equals is the best.
#[tokio::test]
async fn a_search_answers_with_as_many_pages_as_are_wanted() -> Result<()> {
    let library = Library::new().await?;
    let place = zettel_api::ParentRef::Page {
        page_id: library.pages.root,
    };
    let by_title = ["Kohlrabi", "Kohlrabi soup", "Kohlrabi soup for guests"];
    for title in by_title {
        library.page(place, title, &[]).await?;
    }
    let member = library.member();
    let all = query("kohlrabi");
    let found = library
        .until(member, &all, |it| it.items.len() == 3)
        .await?;
    assert_eq!(
        titles(&found),
        by_title,
        "the more of the title it is, the better"
    );
    for by in ["best", "edited_newest"] {
        let all = with(all.clone(), &json!({ "sort": by }));
        let whole = library.titles(member, &all).await?;
        let first = with(all, &json!({ "limit": 2 }));
        let part = library.search(member, &first).await?;
        assert_eq!(titles(&part), whole[..2], "{by}");
        let rest = with(first, &json!({ "after": part.next }));
        let rest = library.search(member, &rest).await?;
        assert_eq!(titles(&rest), whole[2..], "{by}");
        assert_eq!(rest.next, None);
    }
    assert_eq!(found.next, None);
    library.close().await
}
