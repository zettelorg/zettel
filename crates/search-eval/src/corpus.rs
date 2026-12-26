//! A workspace full of pages with realistic word frequencies, around the hand-written ones.

use anyhow::Result;

use crate::data::{self, Readers, WrittenPage};
use crate::random::{Random, Zipf, index, whole_part};

/// Workspace 0 holds the judged pages. The others exist to be kept out of the results.
const WORKSPACE_SHARES: [f64; 3] = [0.8, 0.18, 0.0196];
/// Access lists per workspace. List 0 is "everyone", 1 is Ana's own, 2 is hidden from her; of the
/// rest she can read the even ones.
pub const LISTS: u32 = 300;
pub const LIST_EVERYONE: u32 = 0;
pub const LIST_ANA: u32 = 1;
pub const LIST_HIDDEN: u32 = 2;

#[derive(Debug, Clone)]
pub struct Block {
    pub is_heading: bool,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct Page {
    /// Unique in the corpus.
    pub number: u32,
    pub workspace: u32,
    pub list: u32,
    pub title: String,
    pub blocks: Vec<Block>,
    pub author: String,
    /// Days since the last edit.
    pub age: f64,
    pub depth: u32,
    /// Ana's visits in 90 days and days since the last one.
    pub visits: Option<(u32, f64)>,
    pub favourite: bool,
    /// The id in `pages.toml`, for a hand-written page.
    pub written: Option<String>,
}

#[must_use]
pub fn ana_can_read(list: u32) -> bool {
    list == LIST_ANA || (list != LIST_HIDDEN && list.is_multiple_of(2))
}

#[derive(Debug)]
pub struct Corpus {
    seed: u64,
    size: u32,
    written: Vec<WrittenPage>,
    /// Pages behind all others, see [`Self::with_notes`].
    more: Vec<WrittenPage>,
    written_titles: Vec<String>,
    /// The words of each judged query with more than one word.
    queries: Vec<Vec<String>>,
    function: Zipf,
    general: Zipf,
    topics: Vec<Zipf>,
    kinds: Vec<String>,
    projects: Vec<String>,
    names: Vec<String>,
    languages: Vec<Zipf>,
}

impl Corpus {
    /// `size` counts all pages of all workspaces.
    pub fn new(seed: u64, size: u32) -> Result<Self> {
        let topics = data::topics()?;
        let split = |words: &str| {
            words
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        let written = data::written_pages()?;
        Ok(Self {
            seed,
            size,
            written_titles: written
                .iter()
                .map(|page| page.title.to_lowercase())
                .collect(),
            written,
            more: Vec::new(),
            queries: data::queries()?
                .iter()
                .map(|query| words(&query.text))
                .filter(|words| words.len() > 1)
                .collect(),
            function: Zipf::new(data::function_words(), 0.95, 1.5),
            general: Zipf::new(data::english(), 1.02, 40.0),
            topics: topics
                .topic
                .iter()
                .map(|t| Zipf::new(split(&t.words), 0.6, 2.0))
                .collect(),
            kinds: split(&topics.titles.kinds),
            projects: split(&topics.titles.projects),
            names: split(&topics.people.names),
            languages: topics
                .languages
                .values()
                .map(|w| Zipf::new(split(w), 0.9, 3.0))
                .collect(),
        })
    }

    /// The same with the pages of [`data::notes_pages`] behind it, in the judged workspace. No other page
    /// changes.
    pub fn with_notes(self) -> Result<Self> {
        let more = data::notes_pages()?;
        Ok(Self { more, ..self })
    }

    #[must_use]
    pub fn size(&self) -> u32 {
        self.size
            .saturating_add(u32::try_from(self.more.len()).unwrap_or(u32::MAX))
    }

    #[must_use]
    pub fn workspace_of(&self, number: u32) -> u32 {
        if number >= self.size {
            return 0;
        }
        let share = f64::from(number) / f64::from(self.size);
        let mut end = 0.0;
        for (workspace, part) in (0..).zip(WORKSPACE_SHARES) {
            end += part;
            if share < end {
                return workspace;
            }
        }
        3
    }

    #[must_use]
    pub fn page(&self, number: u32) -> Page {
        let mut random = Random::for_item(self.seed, u64::from(number));
        match self.written(number) {
            Some(written) => self.written_page(number, written, &mut random),
            None => self.filler_page(number, &mut random),
        }
    }

    /// The id in `pages.toml` of page `number`, if it is a hand-written one.
    #[must_use]
    pub fn written_id(&self, number: u32) -> Option<String> {
        self.written(number).map(|page| page.id.clone())
    }

    /// The written pages are spread through the first workspace, so that their numbers say nothing.
    fn written(&self, number: u32) -> Option<&WrittenPage> {
        if let Some(behind) = number.checked_sub(self.size) {
            return self.more.get(index(behind));
        }
        let step = whole_part(f64::from(self.size) * WORKSPACE_SHARES[0])
            / u32::try_from(self.written.len()).unwrap_or(u32::MAX);
        (step > 0 && number % step == step / 2)
            .then(|| self.written.get(index(number / step)))
            .flatten()
    }

    fn written_page(&self, number: u32, page: &WrittenPage, random: &mut Random) -> Page {
        let mut blocks = vec![Block {
            is_heading: false,
            text: page.body.trim().to_owned(),
        }];
        // Real pages say more than what somebody remembers of them.
        let topic = random.pick(&self.topics);
        self.fill(length(random) / 2, topic, random, &mut blocks);
        Page {
            number,
            workspace: 0,
            list: match page.list {
                Readers::Everyone => LIST_EVERYONE,
                Readers::Ana => LIST_ANA,
                Readers::Hidden => LIST_HIDDEN,
            },
            title: page.title.clone(),
            blocks,
            author: page.by.clone(),
            age: page.age,
            depth: page.path.split('/').map(|_| 1).sum(),
            visits: page.visits,
            favourite: page.favourite,
            written: Some(page.id.clone()),
        }
    }

    fn filler_page(&self, number: u32, random: &mut Random) -> Page {
        let list = match random.unit() {
            share if share < 0.8 => LIST_EVERYONE,
            share if share < 0.82 => LIST_HIDDEN,
            _ => 3 + random.below(LISTS - 3),
        };
        let topic = random.pick(&self.topics);
        let mut blocks = Vec::new();
        let title = if random.chance(0.1) {
            let language = random.pick(&self.languages);
            let title = sentence(language, 2 + random.below(3), random);
            for _ in 0..=length(random) / 12 {
                let text = sentence(language, 6 + random.below(12), random);
                blocks.push(Block {
                    is_heading: false,
                    text,
                });
            }
            title
        } else {
            self.fill(length(random), topic, random, &mut blocks);
            self.title(topic, random)
        };
        let title = if self.is_an_answer(&title) {
            format!("Meeting notes {}", date(random))
        } else {
            title
        };
        let is_visited = ana_can_read(list) && random.chance(200.0 / f64::from(self.size));
        Page {
            number,
            workspace: self.workspace_of(number),
            list,
            title,
            blocks,
            author: random.pick(&self.names).to_lowercase(),
            age: -(1.0 - random.unit()).ln() * 400.0,
            depth: 1 + random.below(5),
            visits: is_visited.then(|| (1 + random.below(8), random.unit() * 60.0)),
            favourite: is_visited && random.chance(0.05),
            written: None,
        }
    }

    /// Whether somebody could rightly say that a page with this title answers a judged query. Filler
    /// pages must not, or a hit would count as a miss. Queries of one word stay ambiguous.
    fn is_an_answer(&self, title: &str) -> bool {
        let own = words(title);
        let answers = |query: &Vec<String>| {
            query.iter().all(|wanted| {
                let start: String = wanted.chars().take(3).collect();
                own.iter().any(|word| word.starts_with(&start))
            })
        };
        let is_copy = self.written_titles.contains(&title.to_lowercase());
        (is_copy && !title.starts_with("Weekly")) || self.queries.iter().any(answers)
    }

    fn title(&self, topic: &Zipf, random: &mut Random) -> String {
        let title = match random.below(100) {
            0..30 => format!("{} {}", topic.draw(random), random.pick(&self.kinds)),
            30..45 => format!(
                "{} {} {}",
                topic.draw(random),
                topic.draw(random),
                random.pick(&self.kinds)
            ),
            45..53 => format!(
                "{} {}",
                random.pick(&self.projects),
                random.pick(&self.kinds)
            ),
            53..60 => format!("Meeting notes {}", date(random)),
            60..62 => "Weekly notes".to_owned(),
            62..68 => format!(
                "{}: {} {}",
                random.pick(&self.names),
                topic.draw(random),
                topic.draw(random)
            ),
            68..73 => format!(
                "ZT-{} {} {}",
                1000 + random.below(60_000),
                topic.draw(random),
                self.general.draw(random)
            ),
            73..76 => String::new(),
            76..88 => format!("{} {}", self.general.draw(random), topic.draw(random)),
            _ => format!(
                "{} {} {}",
                self.general.draw(random),
                self.function.draw(random),
                self.general.draw(random)
            ),
        };
        capitalized(&title)
    }

    /// Adds about `words` words as headings and paragraphs.
    fn fill(&self, words: u32, topic: &Zipf, random: &mut Random, blocks: &mut Vec<Block>) {
        let mut left = words;
        while left > 0 {
            if random.chance(0.2) {
                let text = capitalized(&format!(
                    "{} {}",
                    topic.draw(random),
                    self.general.draw(random)
                ));
                blocks.push(Block {
                    is_heading: true,
                    text,
                });
            }
            let count = (10 + random.below(50)).min(left);
            left -= count;
            let mut text = String::new();
            let mut starts_sentence = true;
            for at in 0..count {
                if at > 0 {
                    text.push(' ');
                }
                let word = self.word(topic, random);
                if starts_sentence {
                    text.push_str(&capitalized(&word));
                } else {
                    text.push_str(&word);
                }
                starts_sentence = random.chance(0.08);
                if starts_sentence {
                    text.push('.');
                }
            }
            blocks.push(Block {
                is_heading: false,
                text,
            });
        }
    }

    fn word(&self, topic: &Zipf, random: &mut Random) -> String {
        match random.unit() {
            share if share < 0.44 => self.function.draw(random).to_owned(),
            share if share < 0.62 => topic.draw(random).to_owned(),
            share if share < 0.95 => self.general.draw(random).to_owned(),
            share if share < 0.965 => random.pick(&self.names).clone(),
            // Numbers, codes and names that hardly occur twice, and misspelled words: they make up
            // most of the word list of a real workspace.
            share if share < 0.98 => code(random),
            share if share < 0.99 => invented(random),
            _ => misspelled(self.general.draw(random), random),
        }
    }
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .replace(['é', 'è', 'ê'], "e")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Log-normal: half of the pages have fewer than 130 words, one in a hundred more than 1,700.
fn length(random: &mut Random) -> u32 {
    whole_part(130.0 * (random.normal() * 1.1).exp()).clamp(4, 6000)
}

fn sentence(words: &Zipf, count: u32, random: &mut Random) -> String {
    let words: Vec<&str> = (0..count).map(|_| words.draw(random)).collect();
    capitalized(&words.join(" "))
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

fn date(random: &mut Random) -> String {
    format!(
        "20{}-{:02}-{:02}",
        22 + random.below(5),
        1 + random.below(12),
        1 + random.below(28)
    )
}

fn code(random: &mut Random) -> String {
    const LETTERS: [char; 26] = [
        'A', 'B', 'C', 'D', 'E', 'F', 'G', 'H', 'I', 'J', 'K', 'L', 'M', 'N', 'O', 'P', 'Q', 'R',
        'S', 'T', 'U', 'V', 'W', 'X', 'Y', 'Z',
    ];
    match random.below(6) {
        0 => random.below(3000).to_string(),
        1 => date(random),
        2 => format!("ZT-{}", 1000 + random.below(60_000)),
        3 => format!(
            "10.{}.{}.{}",
            random.below(30),
            random.below(256),
            random.below(256)
        ),
        4 => format!("{:08x}", random.number() & u64::from(u32::MAX)),
        _ => format!("{}{}", random.pick(&LETTERS), 1000 + random.below(9000)),
    }
}

/// A pronounceable word nobody knows, such as a product or a village.
fn invented(random: &mut Random) -> String {
    const START: [&str; 14] = [
        "b", "br", "d", "f", "gr", "k", "l", "m", "n", "p", "r", "s", "st", "v",
    ];
    const MIDDLE: [&str; 8] = ["a", "e", "i", "o", "u", "au", "ei", "ou"];
    const END: [&str; 9] = ["", "l", "n", "r", "s", "t", "m", "nd", "rk"];
    (0..2 + random.below(2))
        .map(|_| {
            format!(
                "{}{}{}",
                random.pick(&START),
                random.pick(&MIDDLE),
                random.pick(&END)
            )
        })
        .collect()
}

fn misspelled(word: &str, random: &mut Random) -> String {
    let mut chars: Vec<char> = word.chars().collect();
    if chars.len() > 3 {
        let inner = u32::try_from(chars.len() - 2).unwrap_or(u32::MAX);
        let at = 1 + index(random.below(inner));
        if random.chance(0.5) {
            chars.swap(at, at + 1);
        } else {
            chars.remove(at);
        }
    }
    chars.into_iter().collect()
}
