//! The tree of an export as HTML, with a link to every page: `index.html`. It is written a few entries at a
//! time, since it is as long as the workspace is large.

use crate::html::Html;
use crate::names::{Name, UNTITLED};
use crate::plan::Plan;

/// How far the tree is written.
#[derive(Debug, Default)]
pub(crate) struct Index {
    /// The next page, in the order of the plan.
    next: usize,
    /// How many lists are open, one in another. In each but the innermost, an item is open too.
    open: usize,
    /// The folder at the top whose pages are being written.
    folder: Option<Name>,
}

impl Index {
    /// The beginning of the document.
    pub(crate) fn begin(title: &str) -> Html {
        let mut out = Html::document(title);
        out.open("h1", &[]).text(title).close("h1").line();
        out
    }

    /// The next entries, at most so many. `None` once every page is written: [`Self::end`] comes then.
    pub(crate) fn step(&mut self, plan: &Plan, most: usize) -> Option<Html> {
        plan.at(self.next)?;
        let mut out = Html::new();
        for _ in 0..most {
            let Some((place, _)) = plan.at(self.next) else {
                break;
            };
            self.next += 1;
            let folder = plan.top_folder(place);
            let level = plan.depth(place) - usize::from(folder.is_some());
            if level == 0 && folder != self.folder.as_ref() {
                self.close_to(&mut out, 0);
                self.folder = folder.cloned();
                let name = folder.map_or("", Name::as_str);
                out.open("h2", &[]).text(name).close("h2").line();
            }
            if level + 1 > self.open {
                out.open("ul", &[]);
                self.open += 1;
            } else {
                self.close_to(&mut out, level + 1);
            }
            let Some(path) = plan.path(place) else {
                continue;
            };
            let title = Some(plan.title(place)).filter(|title| !title.is_empty());
            out.line().open("li", &[]);
            out.open(
                "a",
                &[("href", path.seen_from(std::iter::empty()).as_str())],
            );
            out.text(title.unwrap_or(UNTITLED)).close("a");
        }
        Some(out)
    }

    /// Ends the item that is open, and the lists around it until only `keep` are open.
    fn close_to(&mut self, out: &mut Html, keep: usize) {
        if self.open == 0 {
            return;
        }
        out.close("li");
        while self.open > keep.max(1) {
            out.close("ul").close("li");
            self.open -= 1;
        }
        if keep == 0 {
            out.close("ul").line();
            self.open = 0;
        }
    }

    /// The end of the document.
    pub(crate) fn end(&mut self) -> Html {
        let mut out = Html::new();
        self.close_to(&mut out, 0);
        out.end();
        out
    }
}
