//! Choices by voice (spec 066 T089, US4): how haex reads out the agent's question and which option a
//! spoken answer means. haex-vault maps the answer itself from fixed words and the names of the
//! options. An action runs on with the chosen option without another approval, so whatever does not
//! name exactly one option chooses none.

use serde::Deserialize;
use uuid::Uuid;

use crate::chat::choices::ChoiceAnswer;
use crate::chat::tools::ChoiceOption;

use super::approval::{self, Reply};
use super::lexicon::{self, lexicon};
use super::phrases;

/// How many options haex reads out; more are narrowed down first.
const MAX_SPOKEN: usize = 3;
/// How many words of an option haex says.
const MAX_OPTION_WORDS: usize = 12;
/// From this length on a spoken word also means a longer one ("Montag", "Montagsrunde").
const MIN_PREFIX_CHARS: usize = 4;
/// Articles French and Italian shorten onto the next word: "l'ultima", "dell'équipe".
const ELIDED: [&str; 7] = ["l'", "d'", "all'", "dall'", "dell'", "nell'", "sull'"];
/// The word list has `hear.ordinal.1` to `hear.ordinal.5`; `ask_user` offers no more options.
const ORDINALS: usize = 5;

/// The parts of `chat-choice-request` the question needs.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub request_id: Uuid,
    question: Option<String>,
    #[serde(default)]
    field: Option<String>,
    #[serde(default)]
    value: String,
    #[serde(default)]
    options: Vec<ChoiceOption>,
}

/// An open choice: the question and the options that are still possible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    question: Option<String>,
    /// What an action was asked for and could not resolve.
    value: String,
    /// The answer goes into an action that already has its approval.
    for_action: bool,
    options: Vec<ChoiceOption>,
}

/// What a spoken answer to an [`Offer`] means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    Answer(ChoiceAnswer),
    /// Fits several options, but not all of them: haex asks again with these.
    Narrowed(Offer),
    /// Names no option; haex asks once more, then leaves it.
    Unclear,
}

/// One part of an utterance.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    /// A position, as an index into the options.
    Position(usize, Vec<String>),
    /// Says nothing about which option: "die", "bitte", "nehme ich".
    Extra,
    /// Leads to an attribute: "von", "mit".
    About,
    Word(String),
}

impl From<Request> for Offer {
    fn from(request: Request) -> Self {
        Self {
            question: request.question,
            value: request.value,
            for_action: request.field.is_some(),
            options: request
                .options
                .into_iter()
                .filter(|option| option.unavailable.is_none())
                .collect(),
        }
    }
}

impl Offer {
    /// The question as haex speaks it: with the options when they are few enough, else with their
    /// number and the request for an attribute.
    pub fn text(&self, language: &str) -> String {
        let say = |id: &str, args: &[(&str, &str)]| lexicon::say(id, language, args);
        let question = match self.question.as_deref().map(str::trim) {
            Some(question) if question.ends_with(['.', '?', '!', ':', '…']) => {
                question.to_owned()
            }
            Some(question) if !question.is_empty() => format!("{question}."),
            _ => say("say.choice.which", &[("value", &self.value)]),
        };
        let offered = match self.options.as_slice() {
            [] => vec![say("say.choice.none", &[])],
            [only] => vec![say("say.choice.only", &[("option", &short(&only.label))])],
            options if self.reads_out() => options
                .iter()
                .enumerate()
                .map(|(i, option)| {
                    let id = format!("say.choice.{}", i + 1);
                    say(&id, &[("option", &short(&option.label))])
                })
                .collect(),
            options => vec![say(
                "say.choice.many",
                &[("count", &options.len().to_string())],
            )],
        };
        format!("{question} {}", offered.join(" "))
    }

    fn reads_out(&self) -> bool {
        self.options.len() <= MAX_SPOKEN
    }

    /// What `text` answers.
    pub fn hear(&self, language: &str, text: &str) -> Heard {
        match self.fitting(language, text) {
            Fit::One(i) => Heard::Answer(ChoiceAnswer::Option {
                value: self.options[i].value.clone(),
            }),
            Fit::Declined => Heard::Answer(ChoiceAnswer::Cancel),
            Fit::Several(fits) => Heard::Narrowed(Self {
                options: fits.into_iter().map(|i| self.options[i].clone()).collect(),
                ..self.clone()
            }),
            // The agent makes sense of other words itself, and what it does then needs its own
            // approval. An action would run with whatever was understood, so it takes only a name,
            // and only when there was nothing to choose from.
            Fit::None if self.for_action && !(self.options.is_empty() && names(language, text)) => {
                Heard::Unclear
            }
            Fit::None => Heard::Answer(ChoiceAnswer::Text {
                text: text.trim().to_owned(),
            }),
        }
    }

    fn fitting(&self, language: &str, text: &str) -> Fit {
        let said = words(text);
        let asks = |text: &str| text.contains('?');
        if let Some(i) = self.only_one(|label| words(label) == said && (asks(label) || !asks(text)))
        {
            return Fit::One(i);
        }
        if declines(language, text) {
            return self
                .only_one(|label| declines(language, label))
                .map_or(Fit::Declined, Fit::One);
        }
        if approval::classify(language, text) == Reply::Yes {
            if self.options.len() == 1 {
                return Fit::One(0);
            }
            // "Ja, gerne" means "Ja, anlegen".
            let yes = lexicon().phrases("hear.yes", language);
            let same_yes = |label: &str| {
                let label = words(label);
                yes.iter()
                    .any(|phrase| said.starts_with(phrase) && label.starts_with(phrase))
            };
            return self.only_one(same_yes).map_or(Fit::None, Fit::One);
        }
        if asks(text) || lexicon::hears("hear.not", language, text) {
            return Fit::None;
        }
        let parts = parts(language, &said, self.options.len());
        if parts
            .iter()
            .all(|part| matches!(part, Part::Position(..) | Part::Extra))
        {
            return self.position(language, &parts);
        }
        self.attribute(language, &parts)
    }

    /// The option at the one position `parts` name. An option that carries the same number in its
    /// name could be meant too: with "Version 2" and "Version 1", "zwei" chooses nothing.
    fn position(&self, language: &str, parts: &[Part]) -> Fit {
        let mut named = parts.iter().filter_map(|part| match part {
            Part::Position(i, phrase) => Some((*i, phrase)),
            _ => None,
        });
        // Positions count what haex read out.
        let Some((at, phrase)) = named.next().filter(|_| self.reads_out()) else {
            return Fit::None;
        };
        if at >= self.options.len() || named.any(|(other, _)| other != at) {
            return Fit::None;
        }
        let same = ordinal_rows()
            .into_iter()
            .map(|(id, _)| lexicon().phrases(&id, language))
            .find(|row| row.contains(phrase))
            .unwrap_or_default();
        let numbered_otherwise = self.options.iter().enumerate().any(|(i, option)| {
            let label = words(&option.label);
            i != at && same.iter().any(|phrase| contains(&label, phrase))
        });
        if numbered_otherwise {
            Fit::None
        } else {
            Fit::One(at)
        }
    }

    /// The options whose name has every word that says something.
    fn attribute(&self, language: &str, parts: &[Part]) -> Fit {
        let wanted = content(parts);
        if wanted.is_empty() {
            return Fit::None;
        }
        let same = |label: &str| {
            let label = words(label);
            content(&self::parts(language, &label, 0)) == wanted
        };
        if let Some(i) = self.only_one(same) {
            return Fit::One(i);
        }
        let mut fits = self.all(|label| {
            let label = words(label);
            wanted.iter().all(|word| label.contains(word))
        });
        if fits.is_empty() {
            fits = self.all(|label| {
                let label = words(label);
                wanted.iter().all(|word| {
                    let long = word.chars().count() >= MIN_PREFIX_CHARS;
                    label
                        .iter()
                        .any(|other| other == word || (long && other.starts_with(word.as_str())))
                })
            });
        }
        match fits.as_slice() {
            [one] => Fit::One(*one),
            [] => Fit::None,
            all if all.len() == self.options.len() => Fit::None,
            _ => Fit::Several(fits),
        }
    }

    fn all(&self, fits: impl Fn(&str) -> bool) -> Vec<usize> {
        self.options
            .iter()
            .enumerate()
            .filter(|(_, option)| fits(&option.label))
            .map(|(i, _)| i)
            .collect()
    }

    fn only_one(&self, fits: impl Fn(&str) -> bool) -> Option<usize> {
        match self.all(fits).as_slice() {
            [one] => Some(*one),
            _ => None,
        }
    }
}

/// Which options an utterance fits, as indexes.
enum Fit {
    One(usize),
    Several(Vec<usize>),
    Declined,
    None,
}

/// The words of `text` without an article shortened onto them.
fn words(text: &str) -> Vec<String> {
    let bare = |word: String| {
        // "D'accord" is a yes, not a name.
        if word.starts_with("d'accord") {
            return word;
        }
        ELIDED
            .iter()
            .find_map(|article| word.strip_prefix(article))
            .filter(|rest| !rest.is_empty())
            .map(str::to_owned)
            .unwrap_or(word)
    };
    lexicon::words(text).into_iter().map(bare).collect()
}

/// Whether `text` is a no and nothing else: "nein, danke", but not "nein, die zweite".
fn declines(language: &str, text: &str) -> bool {
    let said = words(text);
    let rows = ["hear.no", "hear.endExtra", "hear.choiceExtra"];
    let known = rows.map(|id| lexicon().phrases(id, language)).concat();
    lexicon::hears("hear.no", language, text) && approval::consists_of(&said, &known)
}

/// Whether `text` can be the name an action asked for: no question, no no or negation, no bare
/// yes, and more than filler words.
fn names(language: &str, text: &str) -> bool {
    !text.contains('?')
        && !lexicon::hears("hear.no", language, text)
        && !lexicon::hears("hear.not", language, text)
        && approval::classify(language, text) != Reply::Yes
        && !phrases::only_filler(language, content(&parts(language, &words(text), 0)))
}

/// The rows of the word list that name a position; `None` is the last one.
fn ordinal_rows() -> Vec<(String, Option<usize>)> {
    let mut rows: Vec<_> = (0..ORDINALS)
        .map(|i| (format!("hear.ordinal.{}", i + 1), Some(i)))
        .collect();
    rows.push(("hear.ordinal.last".to_owned(), None));
    rows
}

/// Splits `said` into its parts, the longest known phrase first. `count` options are offered.
fn parts(language: &str, said: &[String], count: usize) -> Vec<Part> {
    let mut known: Vec<(&Vec<String>, Part)> = Vec::new();
    for (id, at) in ordinal_rows() {
        let at = at.unwrap_or(count.saturating_sub(1));
        let row = lexicon().phrases(&id, language);
        known.extend(row.iter().map(|p| (p, Part::Position(at, p.clone()))));
    }
    for (id, part) in [
        ("hear.choiceExtra", Part::Extra),
        ("hear.yes", Part::Extra),
        ("hear.choiceAbout", Part::About),
    ] {
        let row = lexicon().phrases(id, language);
        known.extend(row.iter().map(|p| (p, part.clone())));
    }
    known.retain(|(phrase, _)| !phrase.is_empty());
    known.sort_by_key(|(phrase, _)| std::cmp::Reverse(phrase.len()));
    let mut parts = Vec::new();
    let mut rest = said;
    while let Some(word) = rest.first() {
        let (part, length) = known
            .iter()
            .find(|(phrase, _)| rest.starts_with(phrase))
            .map_or((Part::Word(word.clone()), 1), |(phrase, part)| {
                (part.clone(), phrase.len())
            });
        parts.push(part);
        rest = &rest[length..];
    }
    parts
}

/// The words that say which option is meant; next to an attribute a number is one of them.
fn content(parts: &[Part]) -> Vec<String> {
    parts
        .iter()
        .flat_map(|part| match part {
            Part::Position(_, phrase) => phrase.clone(),
            Part::Word(word) => vec![word.clone()],
            Part::Extra | Part::About => Vec::new(),
        })
        .collect()
}

fn contains(words: &[String], phrase: &[String]) -> bool {
    !phrase.is_empty() && words.windows(phrase.len()).any(|window| window == phrase)
}

/// `label` with at most [`MAX_OPTION_WORDS`] words and without its own full stop.
fn short(label: &str) -> String {
    let words: Vec<&str> = label.split_whitespace().take(MAX_OPTION_WORDS).collect();
    words.join(" ").trim_end_matches('.').to_owned()
}
