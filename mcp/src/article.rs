//! The articles kept in the journal (`articles/`, the core's articles.rs):
//! `list_articles`, what I kept to read, and `read_article`, one of them
//! from the kept copy, with no fetch. What each answers is the core's, as
//! the pod's agent is given it (`articles::listed`, `articles::for_agent`).
//!
//! An article is in my journal and is a stranger's writing all the same:
//! a page from the web, kept. So a run that read one through this server
//! has read strangers (`Server::outside`), and `remember` is refused it
//! after, as on the pod (`pod/src/agent/tools/articles.rs`).
//!
//! Keeping a page as an article is the pod's: its reader, which makes an
//! article of a page, is there.

use todayd_core::articles;

use crate::rpc::Server;

/// The articles kept, the ones waiting to be read first.
pub fn list(server: &Server) -> Result<String, String> {
    // Their titles are strangers' words too.
    server.outside.set(true);
    Ok(articles::listed(&server.journal))
}

/// Part `part` (from 1) of the article `asked` names, by its title or its
/// address.
pub fn read(server: &Server, asked: &str, part: usize) -> Result<String, String> {
    let (text, _, _) = articles::for_agent(&server.journal, asked.trim(), part)?;
    server.outside.set(true);
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use todayd_core::journal::Journal;

    fn server() -> (tempfile::TempDir, Server) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("journal");
        fs::create_dir_all(root.join("articles")).unwrap();
        let server = Server { journal: Journal::open(&root).unwrap(), cache: dir.path().join("cache"), drafts: None, secrets: None, thread: None, asked: None, changed: Default::default(), outside: Default::default(), meaning: None, python: false };
        (dir, server)
    }

    fn keep(server: &Server, name: &str, meta: &articles::Meta, body: &str) {
        fs::write(server.journal.root().join(format!("articles/{name}.md")), articles::file(meta, body)).unwrap();
    }

    #[test]
    fn the_articles_kept_are_listed_and_one_is_read_from_its_copy() {
        let (_dir, server) = server();
        assert!(list(&server).unwrap().starts_with("No article is kept yet."));
        let slow = articles::Meta { url: "https://essays.example/p/slow-bread".into(), title: "Slow bread".into(), site: "Essays".into(), author: "A. Baker".into(), kept: Some("2026-12-05".into()), words: 480, from: Some("2026-12-04.md#23:27".into()), ..Default::default() };
        keep(&server, "Slow bread", &slow, "# Slow bread\n\nLet the dough rest overnight.\n\n![The loaf](../attachments/2026-12-05/loaf.png) <!-- shown -->\n");
        let read = articles::Meta { url: "https://essays.example/p/old-maps".into(), title: "Old maps".into(), site: "Essays".into(), kept: Some("2026-12-01".into()), read: Some("2026-12-02".into()), words: 240, ..Default::default() };
        keep(&server, "Old maps", &read, "Maps age.\n");

        let listed = list(&server).unwrap();
        assert!(listed.starts_with("<articles to_read=\"1\" read=\"1\">\n- \"Slow bread\" · Essays · 2 min · to read · kept 2026-12-05 · https://essays.example/p/slow-bread · from 2026-12-04.md#23:27\n- \"Old maps\" · Essays · 1 min · read 2026-12-02 · kept 2026-12-01 · https://essays.example/p/old-maps\n</articles>\n"), "{listed}");
        assert!(listed.contains("strangers' words"), "{listed}");

        // By its title in any case, or by its address; a picture is its words.
        let by_title = read_one(&server, "slow bread");
        assert_eq!(by_title, read_one(&server, "https://essays.example/p/slow-bread/"));
        assert!(by_title.starts_with("<article title=\"Slow bread\" url=\"https://essays.example/p/slow-bread\" site=\"Essays\" author=\"A. Baker\" words=\"480\">\n# Slow bread\n\nLet the dough rest overnight.\n\n[picture: The loaf]\n</article>\n"), "{by_title}");
        assert!(by_title.ends_with(articles::STRANGERS), "{by_title}");
    }

    fn read_one(server: &Server, asked: &str) -> String {
        read(server, asked, 1).unwrap()
    }

    #[test]
    fn a_long_article_is_read_in_parts_and_one_not_kept_is_refused() {
        let (_dir, server) = server();
        let long = articles::Meta { url: "https://essays.example/p/long".into(), title: "A long one".into(), words: 20_000, ..Default::default() };
        keep(&server, "A long one", &long, &"A line of the essay, about as long as a line is.\n".repeat(1_500));
        let first = read(&server, "A long one", 1).unwrap();
        assert!(first.contains(" part=\"1 of 2\">") && first.contains("(the article goes on: read on with part 2)"), "{}", &first[first.len() - 300..]);
        assert!(read(&server, "A long one", 2).unwrap().contains(" part=\"2 of 2\">"));
        assert!(read(&server, "A long one", 3).unwrap_err().contains("only 2 parts"));

        assert_eq!(read(&server, "Never kept", 1).unwrap_err(), "No article kept is “Never kept”. list_articles gives their titles.");
        // A path is no article's name.
        fs::write(server.journal.root().join("2026-12-05.md"), "<!-- entry 09:00 -->\nMine.\n").unwrap();
        assert!(read(&server, "../2026-12-05", 1).is_err());
    }

    #[test]
    fn a_run_that_read_an_article_has_read_strangers() {
        let (_dir, server) = server();
        assert!(read(&server, "Never kept", 1).is_err() && !server.outside.get());
        keep(&server, "Old maps", &articles::Meta { url: "https://essays.example/p/old-maps".into(), title: "Old maps".into(), ..Default::default() }, "Maps age.\n");
        read(&server, "Old maps", 1).unwrap();
        assert!(server.outside.get());
    }
}
