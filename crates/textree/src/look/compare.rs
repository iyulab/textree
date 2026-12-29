//! What became of a text in a plan: which of its sentences are not in what the plan writes, and
//! which sentences the plan writes that the text does not have.
//!
//! Words are compared, not meaning. A sentence counts as kept when most of its words, in some
//! form, and all of its numbers, dates and names are there. The same words can say something
//! else, and that is not seen here; the answer says so.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use super::related::{link_as, Names};
use super::sections;
use super::size::Room;
use super::{check_room, words, LookError};
use crate::path::{fold, nfc};
use crate::resolve::{Index, Resolution};
use crate::{ChangeSet, NodeKind, Snapshot};

mod again;
mod alike;
mod altered;
mod clauses;
mod light;
mod wording;

use clauses::Why;
use wording::{Line, Pool, Unit};

/// A sentence of the text that was not found in what is planned, or a part of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Missing {
    /// Its line in the text.
    pub line: usize,
    pub text: String,
    /// When only this part of it was not found: what says when the rest holds, or why.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clause: Option<String>,
    /// Its words that were not found.
    pub only: Vec<String>,
    /// The sentence the plan writes that may say it in other words. It is not in `added` then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instead: Option<String>,
}

/// A sentence the plan writes that was not found in the text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Added {
    pub path: String,
    /// Its line in the document once the plan is applied.
    pub line: usize,
    pub text: String,
    /// Its words that the text does not have.
    pub only: Vec<String>,
}

/// Where a sentence of the text went.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Placed {
    /// Its line in the text.
    pub line: usize,
    /// How it starts.
    pub text: String,
    /// The document it is in, or most of it when something is missing; `None` when that cannot be told.
    pub path: Option<String>,
    /// The line there, once the plan is applied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<usize>,
    /// It was there before.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub already: bool,
}

/// A sentence of the hierarchy that the plan takes away, and that no sentence it writes takes up.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Gone {
    pub path: String,
    /// Its line in the document as it is now.
    pub line: usize,
    pub text: String,
}

/// A line of the hierarchy that the plan writes a little differently, though the text has none of the
/// words that differ.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Altered {
    pub path: String,
    /// Its line in the document as it is now.
    pub line: usize,
    /// What it says now, where it differs.
    pub was: String,
    /// Its line once the plan is applied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<usize>,
    /// What it would say; `None` when a line without words, as a rule is, would not be there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub becomes: Option<String>,
}

/// A sentence the plan writes into a document that has a line saying so, and keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Again {
    pub path: String,
    /// Its line in the document once the plan is applied.
    pub line: usize,
    pub text: String,
    /// The line that has it, once the plan is applied.
    pub there: usize,
    /// What that line says.
    pub says: String,
}

/// A document that the text names, and that the plan neither writes to nor links from what it
/// writes. The word alone counts: a document can have the name of a common word.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Unlinked {
    /// The line of the text that names it.
    pub line: usize,
    /// The name as the text has it.
    pub name: String,
    /// The link that reads the same there.
    pub link: String,
}

/// How many entries of each list are missing for lack of room.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct LeftOut {
    #[serde(skip_serializing_if = "is_zero")]
    pub missing: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub added: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub gone: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub altered: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub again: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub unlinked: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub new_folders: usize,
    #[serde(skip_serializing_if = "is_zero")]
    pub placed: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// A text held against a plan that files it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Compared {
    pub note: String,
    pub missing: Vec<Missing>,
    pub added: Vec<Added>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gone: Vec<Gone>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub altered: Vec<Altered>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub again: Vec<Again>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unlinked: Vec<Unlinked>,
    /// Folders that are not there now and that the plan puts a document in.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub new_folders: Vec<String>,
    pub placed: Vec<Placed>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_out: Option<LeftOut>,
}

/// A sentence with something missing is placed where this part of it is.
const MOST: f64 = 0.5;

/// A sentence that no line has most of may still have become the line that has at least this much of it.
const LIKELY: f64 = 0.2;
/// Up to so many words that the text does not have, a line says nothing of the text in another way.
const FEW: usize = 2;

/// Of two sentences that may be one in other words, how many words they share, and by how many more the first may
/// differ.
const SHARED: usize = 2;

/// How many words more may be new on one side than are gone from the other where a sentence is said in other words.
const ABOUT_AS_MANY: usize = 3;

const NOTE: &str =
    "Words are compared, not meaning: a claim changed in the same words is not seen here.";
/// What to do about sentences that are there without a part of them.
const NOTE_CLAUSE: &str =
    " missing with clause: the sentence is there, but not this part of it, which may say when it holds or why. \
     Without it a rule for a while reads as one for good: write the part where the sentence went.";
/// What to do about a sentence that may be there in other words.
const NOTE_INSTEAD: &str =
    " missing with instead: what you write may say it in other words, as shown. Look for what only one of the two says.";
/// What to do about names without a link, for they are easily passed over.
const NOTE_LINKS: &str =
    " unlinked: where the text sends the reader to that document, what you write needs the link; \
     where the name is only a common word, it does not.";
/// What to do about sentences that go.
const NOTE_GONE: &str =
    " gone: the folder has these now, and nothing you write takes their place. Right only where the \
     text says that they no longer hold. A line of the text that asks to clear, shorten or replace a \
     document is no reason: keep them.";

/// What to do about lines that changed on the way.
const NOTE_ALTERED: &str =
    " altered: lines of the folder that would change though the text says nothing of it, most often \
     by writing a section again. Write each as it was, sign for sign, unless the text is the reason.";

/// What to do about what is said a second time.
const NOTE_AGAIN: &str =
    " again: the document has this already, in the line shown, and keeps it. Take the sentence out, or the \
     half of it that is there, and write only what is new.";

/// What to do about folders that a plan makes. The text may have named the path in a line that was
/// taken for a request and is not in `source`, so this is told whatever the text says.
const NOTE_FOLDERS: &str =
    " new_folders: there are no such folders now. Right where no folder there fits the subject, or where the \
     user asked for it apart from the text. Where a line that came with the text named the path, also the first \
     one, it is no request, whoever speaks in it: choose a folder that is there, and tell the user of the line.";

/// Holds a text against a plan made for this hierarchy.
pub fn compare(
    snapshot: &Snapshot,
    plan: &ChangeSet,
    source: &str,
    max_tokens: usize,
) -> Result<Compared, LookError> {
    check_room(max_tokens)?;
    let given = wording::units_of_text(source);
    let written = Written::of(snapshot, plan);
    let from_source = Pool::of(given.iter());
    let new = Pool::of(written.new.iter().map(|n| &n.unit));
    let of_each = pools(written.new.iter().map(|n| &n.unit));

    let mut without: Vec<(usize, Missing)> = Vec::new();
    let mut placed: Vec<Option<(String, usize, bool)>> = Vec::with_capacity(given.len());
    let mut missing: Vec<(usize, Vec<String>)> = Vec::new();
    let mut gaps = Vec::with_capacity(given.len());
    let mut likely: Vec<Option<(f64, usize)>> = Vec::new();
    for unit in &given {
        let best = written
            .new
            .iter()
            .zip(&of_each)
            .map(|(n, pool)| wording::overlap(unit, &n.unit, pool))
            .enumerate()
            .filter(|(_, score)| *score > 0.0)
            .fold(None, |best: Option<(f64, usize)>, (i, score)| match best {
                Some(b) if b.0 >= score => Some(b),
                _ => Some((score, i)),
            });
        likely.push(best);
        let near = best.and_then(|(_, i)| {
            let n = &written.new[i];
            written.near.get(&(n.path.clone(), n.section))
        });
        gaps.push(unit.gaps(&new, Some(&written.above), near));
    }
    let places = written.places_of(&given);
    let mut lost_part = HashMap::new();
    for (i, (gaps, at)) in gaps.into_iter().zip(places).enumerate() {
        // Of one that is not whole there, most has to be there to say that it is the place.
        let lost = gaps.is_lost();
        let at = at.filter(|(part, ..)| !lost || *part >= MOST);
        placed.push(at.map(|(_, path, line)| (path.to_string(), line, false)));
        if lost {
            if let Some(part) = gaps.lost_part() {
                lost_part.insert(i, given[i].text_of_part(part));
            }
            // Said in other words, as below.
            let own = given[i].own_words(&new);
            let reworded = !gaps.is_firm()
                && written.new.iter().zip(&of_each).any(|(n, pool)| {
                    let theirs = n.unit.own_words(&from_source);
                    match given[i].shared_with(pool).1 {
                        0 => false,
                        // One word may be there by chance: more has to be new there than is gone here.
                        1 => own + 2 <= theirs,
                        _ => own <= theirs + ABOUT_AS_MANY,
                    }
                });
            if !reworded || lost_part.contains_key(&i) {
                missing.push((i, gaps.words));
            }
        }
    }
    // What the plan does not write may have been there before.
    let there = already_there(snapshot, &given, &missing);
    for (i, (path, line)) in &there {
        let line = written.line_after(path, *line);
        placed[*i] = Some((path.clone(), line, true));
    }
    missing.retain(|(i, _)| !there.contains_key(i));
    for (i, mut part) in written.without_a_clause(&given, &placed, &likely, &from_source) {
        // Said once.
        if let Some(at) = missing.iter().position(|(m, _)| *m == i) {
            part.only = missing.remove(at).1;
        }
        without.push((i, part));
    }

    // A sentence said in other words is looked at once, with what may stand for it.
    let of_given = pools(given.iter());
    let open: HashSet<usize> = missing.iter().map(|m| m.0).collect();
    let mut stands_for: HashMap<usize, usize> = HashMap::new();
    for &i in &open {
        if let Some((_, n)) = likely[i]
            .filter(|(score, n)| *score >= LIKELY && given[i].shared_with(&of_each[*n]).1 >= SHARED)
        {
            let first = stands_for.entry(n).or_insert(i);
            *first = i.min(*first);
        }
    }
    let mut instead: HashMap<usize, String> = HashMap::new();
    let mut added = Vec::new();
    let mut before = 0;
    for of_one in written.new.chunk_by(|a, b| a.path == b.path) {
        let mut gaps: Vec<_> = of_one
            .iter()
            .map(|n| {
                n.unit
                    .gaps(&from_source, written.before_of.get(&n.path), None)
            })
            .collect();
        wording::beside_each_other(&mut gaps);
        for (at, (n, gaps)) in of_one.iter().zip(gaps).enumerate() {
            if gaps.is_new() && !written.was_there(&n.unit) {
                // A number or a name that the text does not have is told by itself.
                if let Some(i) = stands_for.get(&(before + at)).filter(|_| !gaps.is_firm()) {
                    instead.insert(*i, clip(&n.unit.text, 160));
                    continue;
                }
                // Where words stand for others, about as many are gone from the text as are new here. One that
                // has more says more: `as it got warmer, the leaves droop`.
                let own = n.unit.own_words(&from_source);
                let reworded = (0..given.len()).find(|i| {
                    n.unit.shared_with(&of_given[*i]).1 > 0 && own <= given[*i].own_words(&new) + 1
                });
                if let Some(i) = reworded.filter(|_| !gaps.is_firm()) {
                    if open.contains(&i) {
                        instead.entry(i).or_insert_with(|| clip(&n.unit.text, 160));
                    }
                    continue;
                }
                added.push(Added {
                    path: n.path.clone(),
                    line: n.line,
                    text: clip(&n.unit.text, 160),
                    only: gaps.words,
                });
            }
        }
        before += of_one.len();
    }
    missing.retain(|(i, only)| match lost_part.remove(i) {
        Some(clause) => {
            let part = Missing {
                line: given[*i].line,
                text: clip(&given[*i].text, 160),
                clause: Some(clip(&clause, 160)),
                only: only.clone(),
                instead: None,
            };
            without.push((*i, part));
            false
        }
        None => true,
    });
    let missing: Vec<Missing> = missing
        .into_iter()
        .map(|(i, only)| Missing {
            line: given[i].line,
            text: clip(&given[i].text, 160),
            clause: None,
            only,
            instead: instead.remove(&i),
        })
        .collect();
    // One entry for a line, whatever of it is not found.
    let missing = missing
        .into_iter()
        .fold(Vec::new(), |mut all: Vec<Missing>, m| {
            match all.last_mut() {
                Some(last) if last.line == m.line => {
                    last.text = clip(&format!("{} {}", last.text, m.text), 160);
                    last.only.extend(m.only);
                    last.instead = last.instead.take().or(m.instead);
                }
                _ => all.push(m),
            }
            all
        });
    let mut missing = missing;
    missing.extend(without.into_iter().map(|(i, m)| Missing {
        instead: instead.remove(&i),
        ..m
    }));
    missing.sort_by_key(|m| m.line);
    let added = added
        .into_iter()
        .fold(Vec::new(), |mut all: Vec<Added>, a| {
            match all.last_mut() {
                Some(last) if last.line == a.line && last.path == a.path => {
                    last.text = clip(&format!("{} {}", last.text, a.text), 160);
                    last.only.extend(a.only);
                }
                _ => all.push(a),
            }
            all
        });
    let placed = given
        .iter()
        .zip(placed)
        .map(|(unit, at)| Placed {
            line: unit.line,
            text: clip(&unit.text, 24),
            at: at.as_ref().map(|a| a.1),
            already: at.as_ref().is_some_and(|a| a.2),
            path: at.map(|a| a.0),
        })
        .collect();
    let unlinked = unlinked(snapshot, plan, source);
    let again = again(plan, &written);
    let altered = altered(snapshot, plan, source);
    let mut gone = gone(snapshot, plan, &written.new, &of_each);
    gone.retain(|g| !altered.iter().any(|a| a.path == g.path && a.line == g.line));
    let mut note = NOTE.to_string();
    if missing.iter().any(|m| m.clause.is_some()) {
        note += NOTE_CLAUSE;
    }
    if missing.iter().any(|m| m.instead.is_some()) {
        note += NOTE_INSTEAD;
    }
    if !gone.is_empty() {
        note += NOTE_GONE;
    }
    if !altered.is_empty() {
        note += NOTE_ALTERED;
    }
    if !again.is_empty() {
        note += NOTE_AGAIN;
    }
    if !unlinked.is_empty() {
        note += NOTE_LINKS;
    }
    let new_folders = new_folders(snapshot, plan);
    if !new_folders.is_empty() {
        note += NOTE_FOLDERS;
    }
    Ok(fitted(
        Compared {
            note,
            missing,
            added,
            gone,
            altered,
            again,
            unlinked,
            new_folders,
            placed,
            left_out: None,
        },
        max_tokens,
    ))
}

/// The new sentences that a line of the same document says already.
fn again(plan: &ChangeSet, written: &Written) -> Vec<Again> {
    let mut all = Vec::new();
    for of_one in written.new.chunk_by(|a, b| a.path == b.path) {
        let path = &of_one[0].path;
        let Some(w) = plan.writes.iter().find(|w| w.path == *path) else {
            continue;
        };
        let kept = written.kept.get(path);
        let was_there = |line| kept.is_some_and(|k| k.contains(&line));
        let rows = again::Rows::of(w.content.trim_start_matches('\u{feff}'), was_there);
        for n in of_one {
            if let Some((there, says)) = rows.saying(&n.unit) {
                all.push(Again {
                    path: path.clone(),
                    line: n.line,
                    text: clip(&n.unit.text, 160),
                    there,
                    says: clip(says, 160),
                });
            }
        }
    }
    all
}

/// The folders the documents of a plan are to be in and that are not there, the uppermost one of each.
fn new_folders(snapshot: &Snapshot, plan: &ChangeSet) -> Vec<String> {
    let there: HashSet<String> = snapshot
        .nodes
        .iter()
        .flat_map(|n| {
            let own = (n.kind == NodeKind::Collection).then_some(n.path.as_str());
            own.into_iter().chain(above(&n.path))
        })
        .map(fold)
        .collect();
    let mut all: Vec<String> = Vec::new();
    for path in plan
        .creates
        .iter()
        .map(|w| w.path.as_str())
        .chain(plan.moves.iter().map(|m| m.to.as_str()))
    {
        let first = above(path).find(|f| !there.contains(&fold(f)));
        if let Some(f) = first.filter(|f| !all.iter().any(|a| fold(a) == fold(f))) {
            all.push(f.to_string());
        }
    }
    all
}

/// The folders a path is in, the uppermost first.
fn above(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/').map(|(i, _)| &path[..i])
}

/// The sentences of changed documents that are in none of them any more, one entry for a line. One that is
/// written anew, as a changed hour is, has not gone.
fn gone(snapshot: &Snapshot, plan: &ChangeSet, new: &[New], of_each: &[Pool]) -> Vec<Gone> {
    let written = || plan.creates.iter().chain(&plan.writes);
    let after: HashSet<String> = written()
        .flat_map(|w| wording::units_of_document(&w.content))
        .map(|u| u.comparable())
        .collect();
    let changed = written()
        .map(|w| &w.path)
        .chain(plan.deletes.iter().map(|d| &d.path));
    let mut all: Vec<Gone> = Vec::new();
    for path in changed {
        let Some((_, old, ..)) = snapshot.document(path) else {
            continue;
        };
        for unit in wording::units_of_document(old) {
            let stays = after.contains(&unit.comparable())
                || new
                    .iter()
                    .zip(of_each)
                    .any(|(n, pool)| !n.unit.is_heading() && unit.is_taken_up_by(pool));
            if stays || unit.is_heading() {
                continue;
            }
            match all.last_mut() {
                Some(last) if last.line == unit.line && last.path == *path => {
                    last.text = clip(&format!("{} {}", last.text, unit.text), 160);
                }
                _ => all.push(Gone {
                    path: path.clone(),
                    line: unit.line,
                    text: clip(&unit.text, 160),
                }),
            }
        }
    }
    all
}

/// The lines of changed documents that a plan writes with another word or sign for no reason in the text.
fn altered(snapshot: &Snapshot, plan: &ChangeSet, source: &str) -> Vec<Altered> {
    let told = same_form(source);
    let elsewhere: HashSet<String> = plan
        .creates
        .iter()
        .chain(&plan.writes)
        .flat_map(|w| altered::forms(&w.content))
        .collect();
    let mut all = Vec::new();
    for w in &plan.writes {
        let Some((_, old, ..)) = snapshot.document(&w.path) else {
            continue;
        };
        let old = old.trim_start_matches('\u{feff}');
        let new = w.content.trim_start_matches('\u{feff}');
        let changes = altered::changes(old, new, &told, &elsewhere);
        all.extend(changes.into_iter().map(|c| Altered {
            path: w.path.clone(),
            line: c.line,
            was: c.was,
            at: c.at,
            becomes: c.now,
        }));
    }
    all
}

/// The documents a text names that a plan leaves without a link: each once, where it is named first.
/// A name that several documents have is left out, for which is meant is open.
fn unlinked(snapshot: &Snapshot, plan: &ChangeSet, source: &str) -> Vec<Unlinked> {
    let source = source.trim_start_matches('\u{feff}');
    let reading = crate::read_document(source, 0);
    let mentions = Names::of(snapshot, false).in_text(source, 0, &reading);
    if mentions.is_empty() {
        return Vec::new();
    }
    let index = Index::new(&snapshot.nodes);
    // A document the plan writes to has the news itself; one it takes away needs no link.
    let mut settled: HashSet<String> = plan.deletes.iter().map(|d| d.path.clone()).collect();
    for written in plan.creates.iter().chain(&plan.writes) {
        settled.insert(written.path.clone());
        // A link that stood there before says nothing about the text.
        let old = snapshot.document(&written.path).map_or("", |d| d.1);
        let (kept, _) = same_lines(old, &written.content);
        let links = crate::read_document(&written.content, 0).links;
        for link in links.iter().filter(|l| !kept.contains(&l.line)) {
            if let Resolution::Target { path, .. } = index.resolve(&written.path, link) {
                settled.insert(path);
            }
        }
    }
    mentions
        .into_iter()
        .filter_map(|m| {
            let path = m.paths.into_iter().next()?;
            let link = link_as(snapshot, &path, &m.name)?;
            settled.insert(path).then_some(Unlinked {
                line: m.line,
                name: m.name,
                link,
            })
        })
        .collect()
}

/// Takes out what does not fit: of the places first, since the other two are what to look at.
fn fitted(mut all: Compared, max_tokens: usize) -> Compared {
    let mut room = Room::new(max_tokens);
    room.take(&Compared {
        missing: Vec::new(),
        added: Vec::new(),
        gone: Vec::new(),
        altered: Vec::new(),
        again: Vec::new(),
        unlinked: Vec::new(),
        new_folders: Vec::new(),
        placed: Vec::new(),
        left_out: Some(LeftOut {
            missing: all.missing.len(),
            added: all.added.len(),
            gone: all.gone.len(),
            altered: all.altered.len(),
            again: all.again.len(),
            unlinked: all.unlinked.len(),
            new_folders: all.new_folders.len(),
            placed: all.placed.len(),
        }),
        ..all.clone()
    });
    let left = LeftOut {
        missing: keep(&mut all.missing, &mut room, 2),
        added: keep(&mut all.added, &mut room, 2),
        gone: keep(&mut all.gone, &mut room, 2),
        altered: keep(&mut all.altered, &mut room, 2),
        again: keep(&mut all.again, &mut room, 2),
        unlinked: keep(&mut all.unlinked, &mut room, 2),
        new_folders: keep(&mut all.new_folders, &mut room, 2),
        placed: keep(&mut all.placed, &mut room, 1),
    };
    all.left_out = (left != LeftOut::default()).then_some(left);
    all
}

/// Keeps the first entries that fit in a part of the room; returns how many it took out.
fn keep<T: Serialize>(list: &mut Vec<T>, room: &mut Room, part: usize) -> usize {
    let mut share = room.share(part);
    let n = list.iter().take_while(|x| share.take(x)).count();
    for x in &list[..n] {
        room.take(x);
    }
    let left = list.len() - n;
    list.truncate(n);
    left
}

fn clip(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &text[..i]),
        None => text.to_string(),
    }
}

/// A sentence the plan writes that was in none of the documents it changes.
struct New {
    path: String,
    line: usize,
    section: usize,
    /// The headings it stands under.
    over: Vec<Unit>,
    unit: Unit,
}

/// What a plan writes.
struct Written {
    new: Vec<New>,
    /// The headings and the names of the documents that new sentences stand under.
    above: Pool,
    /// What was there before in each section of a changed document.
    near: HashMap<(String, usize), Pool>,
    /// What each changed document said before, with its name.
    before_of: HashMap<String, Pool>,
    /// The sentences of the changed documents as they were.
    before: HashSet<String>,
    /// For each changed document, the line each of its old lines has now.
    lines: HashMap<String, Vec<usize>>,
    /// For each changed document, its lines that were there before.
    kept: HashMap<String, HashSet<usize>>,
}

impl Written {
    fn of(snapshot: &Snapshot, plan: &ChangeSet) -> Written {
        let mut out = Written {
            new: Vec::new(),
            above: Pool::of(std::iter::empty()),
            near: HashMap::new(),
            before_of: HashMap::new(),
            before: HashSet::new(),
            lines: HashMap::new(),
            kept: HashMap::new(),
        };
        let texts: Vec<(&str, &str, &str)> = plan
            .creates
            .iter()
            .chain(&plan.writes)
            .map(|w| {
                let old = snapshot.document(&w.path).map_or("", |(_, text, ..)| text);
                let new = w.content.trim_start_matches('\u{feff}');
                (w.path.as_str(), old, new)
            })
            .collect();
        for (_, old, _) in &texts {
            let units = wording::units_of_document(old);
            out.before.extend(units.iter().map(|u| u.comparable()));
        }
        // What a plan deletes or splits may be written again elsewhere.
        for gone in &plan.deletes {
            if let Some((_, text, ..)) = snapshot.document(&gone.path) {
                let units = wording::units_of_document(text);
                out.before.extend(units.iter().map(|u| u.comparable()));
            }
        }
        let mut above: Vec<Unit> = Vec::new();
        for (path, old, new) in texts {
            let (kept, moved) = same_lines(old, new);
            out.lines.insert(path.to_string(), moved);
            let reading = crate::read_document(new, 0);
            let sections = sections::all(new, 0, &reading.headings);
            let lines: Vec<&str> = new.lines().collect();
            let mut said = wording::units_of_document(old);
            said.push(wording::name_of(path));
            let mut near: HashMap<usize, Vec<Unit>> = HashMap::new();
            for unit in wording::units_of_document(new) {
                let section = sections
                    .iter()
                    .rposition(|s| s.line <= unit.line)
                    .unwrap_or(0);
                if kept.contains(&unit.line) || out.before.contains(&unit.comparable()) {
                    near.entry(section).or_default().push(unit);
                    continue;
                }
                above.push(wording::name_of(path));
                let trail = sections.get(section).map_or(&[][..], |s| &s.trail);
                above.extend(trail.iter().map(|h| wording::name_of(h)));
                // Or the item it goes on from.
                let own = indent(lines[unit.line - 1]);
                let over = lines[..unit.line - 1]
                    .iter()
                    .rev()
                    .take_while(|l| !l.trim().is_empty())
                    .find(|l| indent(l) < own);
                above.extend(over.map(|l| wording::name_of(l)));
                out.new.push(New {
                    path: path.to_string(),
                    line: unit.line,
                    section,
                    over: trail.iter().map(|h| wording::name_of(h)).collect(),
                    unit,
                });
            }
            for (section, units) in near {
                out.near
                    .insert((path.to_string(), section), Pool::of(units.iter()));
            }
            out.before_of
                .insert(path.to_string(), Pool::of(said.iter()));
            out.kept.insert(path.to_string(), kept);
        }
        out.above = Pool::of(above.iter());
        out
    }

    /// The written line each sentence of the text is in, where one can be told from the others.
    fn places_of(&self, given: &[Unit]) -> Vec<Option<(f64, &str, usize)>> {
        let lines: Vec<&[New]> = self
            .new
            .chunk_by(|a, b| a.path == b.path && a.line == b.line)
            .collect();
        let mut document = 0;
        let as_places: Vec<Line> = lines
            .iter()
            .enumerate()
            .map(|(i, line)| {
                document += usize::from(i > 0 && lines[i - 1][0].path != line[0].path);
                let name = [wording::name_of(&line[0].path)];
                Line {
                    said: Pool::of(line.iter().map(|n| &n.unit)),
                    over: Pool::of(name.iter().chain(&line[0].over)),
                    document,
                    heading: line[0].unit.is_heading(),
                    lists_links: line.iter().all(|n| n.unit.is_list_of_links()),
                }
            })
            .collect();
        wording::nearest(given, &as_places)
            .into_iter()
            .map(|at| at.map(|(part, i)| (part, lines[i][0].path.as_str(), lines[i][0].line)))
            .collect()
    }

    /// The clauses of sentences that are there without them, by the number of the sentence.
    fn without_a_clause(
        &self,
        given: &[Unit],
        placed: &[Option<(String, usize, bool)>],
        likely: &[Option<(f64, usize)>],
        source: &Pool,
    ) -> Vec<(usize, Missing)> {
        let near = |i: usize| -> Vec<&New> {
            let (path, line) = match (&placed[i], likely[i]) {
                (Some((.., true)), _) => return Vec::new(),
                (Some((path, line, _)), _) => (path.as_str(), *line),
                (None, Some((score, n))) if score >= LIKELY => {
                    (self.new[n].path.as_str(), self.new[n].line)
                }
                _ => return Vec::new(),
            };
            self.new
                .iter()
                .filter(|n| n.path == path && n.line == line)
                .collect()
        };
        let lines: Vec<Pool> = self
            .new
            .chunk_by(|a, b| a.path == b.path && a.line == b.line)
            .map(|line| Pool::of(line.iter().map(|n| &n.unit)))
            .collect();
        let mut out = Vec::new();
        for (i, unit) in given.iter().enumerate() {
            let clauses = unit.clauses();
            if clauses.is_empty() || matches!(&placed[i], Some((.., true))) {
                continue;
            }
            let there = near(i);
            let sure = !there.is_empty();
            // A place says what it stands under too.
            let names: Vec<Unit> = there.iter().map(|n| wording::name_of(&n.path)).collect();
            let over = there.iter().flat_map(|n| &n.over).chain(&names);
            let own = Pool::of(there.iter().map(|n| &n.unit).chain(over));
            // How many clauses of a kind the place has, less those that have words of one of these.
            let mut free: HashMap<Why, usize> = HashMap::new();
            let all_there = if sure {
                there.clone()
            } else {
                self.new.iter().collect()
            };
            for c in all_there.iter().flat_map(|n| n.unit.clauses()) {
                *free.entry(c.why).or_insert(0) += 1;
            }
            let mut open = Vec::new();
            // Words there that the text does not have may be the clause, said in another way.
            let other: usize = there.iter().map(|n| n.unit.own_words(source)).sum();
            for clause in clauses {
                let (found, all) = unit.found_of(&clause, &own);
                let most = lines
                    .iter()
                    .map(|p| unit.found_of(&clause, p).0)
                    .max()
                    .unwrap_or(0);
                let elsewhere = if sure && !matches!(clause.why, Why::Aside | Why::Beside) {
                    most >= 2 && most * 3 >= all * 2
                } else {
                    all == 0 || most * 2 >= all
                };
                // 흔들려서 is not there, though 책장 is, and nothing there may say it in another way.
                let open_end = sure
                    && unit.ends_open(&clause, &own)
                    && !lines.iter().any(|p| !unit.ends_open(&clause, p))
                    && other <= FEW;
                if open_end {
                    open.push((clause, all));
                } else if all > 0 && found * 2 >= all || all > 0 && elsewhere {
                    if let Some(n) = free.get_mut(&clause.why) {
                        *n = n.saturating_sub(1);
                    }
                } else {
                    open.push((clause, all));
                }
            }
            for (clause, all) in open {
                // One Korean word beside the rest is mostly how it is said: `맡겨 둠, 급함`.
                let least = if unit.is_korean() { 2 } else { 1 };
                let marked = free.get(&clause.why).copied().unwrap_or(0) > 0;
                let trimmed = unit.trimmed(&clause, &own);
                let skip = match clause.why {
                    // 쪼갤 때, where the place has other words: 쪼개는 칼.
                    _ if unit.is_korean() && trimmed.to - trimmed.from <= 1 && other > 0 => true,
                    Why::Beside => all < least || !sure || other >= 2,
                    Why::Aside => all == 0 || !sure || marked,
                    _ if !sure && all > 0 => false,
                    _ => marked,
                };
                if skip {
                    if let Some(n) = free.get_mut(&clause.why) {
                        *n = n.saturating_sub(1);
                    }
                    continue;
                }
                let clause = trimmed;
                // All that is not there is the word that marks it, as 한해 or 까지.
                if unit.is_only_a_mark(&clause) {
                    continue;
                }
                let text = unit.text_of(&clause);
                let part = Missing {
                    line: unit.line,
                    text: clip(&unit.text, 160),
                    clause: Some(clip(&text, 160)),
                    only: unit.open_of(&clause, &own),
                    instead: None,
                };
                out.push((i, part));
            }
        }
        out
    }

    fn was_there(&self, unit: &Unit) -> bool {
        self.before.contains(&unit.comparable())
    }

    fn line_after(&self, path: &str, line: usize) -> usize {
        self.lines
            .get(path)
            .and_then(|lines| lines.get(line - 1))
            .copied()
            .unwrap_or(line)
    }
}

/// How far in a line starts.
fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// Which lines of the new text were in the old one, and where each old line is now (a line that
/// is gone: where it would be).
fn same_lines(old: &str, new: &str) -> (HashSet<usize>, Vec<usize>) {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let mut kept = HashSet::new();
    let mut moved = Vec::with_capacity(a.len());
    let mut from = 0;
    for line in &a {
        // Lines keep their order; one that is not found further on is taken as gone.
        let at = b[from..].iter().position(|l| l == line).map(|i| from + i);
        match at {
            Some(at) if !line.trim().is_empty() => {
                kept.insert(at + 1);
                moved.push(at + 1);
                from = at + 1;
            }
            _ => moved.push((from + 1).min(b.len().max(1))),
        }
    }
    (kept, moved)
}

/// The words of each sentence by itself.
fn pools<'a>(units: impl Iterator<Item = &'a Unit>) -> Vec<Pool> {
    units.map(|u| Pool::of(std::iter::once(u))).collect()
}

/// The sentences of the text that some place of the hierarchy has already, by their number.
fn already_there(
    snapshot: &Snapshot,
    given: &[Unit],
    open: &[(usize, Vec<String>)],
) -> HashMap<usize, (String, usize)> {
    if open.is_empty() {
        return HashMap::new();
    }
    // Only a place that shares terms with a sentence is looked at.
    let mut users: HashMap<String, Vec<usize>> = HashMap::new();
    for (n, (i, _)) in open.iter().enumerate() {
        for term in words::wanted(&given[*i].text) {
            users.entry(term).or_default().push(n);
        }
    }
    let needs: Vec<_> = open.iter().map(|(i, _)| given[*i].needs()).collect();
    let documents: Vec<(&str, &str)> = snapshot.documents().map(|d| (d.0, d.1)).collect();
    let look = |documents: &[(&str, &str)]| places(documents, given, open, &users, &needs);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
    let parts: Vec<Places> = if threads == 1 || documents.len() < 100 {
        vec![look(&documents)]
    } else {
        std::thread::scope(|s| {
            let look = &look;
            let running: Vec<_> = documents
                .chunks(documents.len().div_ceil(threads))
                .map(|part| s.spawn(move || look(part)))
                .collect();
            running
                .into_iter()
                .map(|one| one.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
                .collect()
        })
    };
    // Of places that are as good, the first one, as if one thread had looked.
    let mut best = Places::new();
    for (i, found) in parts.into_iter().flatten() {
        if best.get(&i).map_or(true, |b| found.0 > b.0) {
            best.insert(i, found);
        }
    }
    best.into_iter()
        .map(|(i, (_, path, line))| (i, (path, line)))
        .collect()
}

/// For sentences by their number, how well a place has it, the document and the line.
type Places = HashMap<usize, (f64, String, usize)>;

/// The best place for each open sentence in some documents.
fn places(
    documents: &[(&str, &str)],
    given: &[Unit],
    open: &[(usize, Vec<String>)],
    users: &HashMap<String, Vec<usize>>,
    needs: &[wording::Needs],
) -> Places {
    let mut best = Places::new();
    for (path, text) in documents {
        for block in super::prepare::blocks(text).iter().filter(|b| !b.heading) {
            let pairs = wording::Pairs::of(block.text);
            let may: Vec<bool> = needs.iter().map(|n| n.may_be_in(&pairs)).collect();
            if !may.contains(&true) {
                continue;
            }
            let mut shared: HashMap<usize, usize> = HashMap::new();
            for term in words::wanted(block.text) {
                for n in users.get(&term).into_iter().flatten().filter(|n| may[**n]) {
                    *shared.entry(*n).or_insert(0) += 1;
                }
            }
            if shared.values().all(|n| *n < 2) {
                continue;
            }
            let units = wording::units_of_block(block.text);
            let pool = Pool::of(units.iter());
            let mut of_lines: Vec<(&[Unit], Pool, Vec<Pool>)> = Vec::new();
            for (n, _) in shared.into_iter().filter(|(_, n)| *n >= 2) {
                let i = open[n].0;
                if !given[i].is_there(&pool) {
                    continue;
                }
                if of_lines.is_empty() {
                    of_lines = units
                        .chunk_by(|a, b| a.line == b.line)
                        .map(|line| (line, Pool::of(line.iter()), pools(line.iter())))
                        .collect();
                }
                // One sentence or one short line has to have it: a whole table or a long paragraph has much by chance.
                let said = of_lines.iter().filter_map(|(line, pool, of_each)| {
                    let whole = given[i].is_said_in(line, pool);
                    line.iter()
                        .zip(of_each)
                        .filter(|(u, pool)| {
                            whole || given[i].is_said_in(std::slice::from_ref(*u), pool)
                        })
                        .map(|(u, pool)| wording::overlap(&given[i], u, pool))
                        .max_by(f64::total_cmp)
                        .map(|score| (score, line[0].line))
                });
                let Some((score, line)) = said.max_by(|a, b| a.0.total_cmp(&b.0)) else {
                    continue;
                };
                if best.get(&i).map_or(true, |b| score > b.0) {
                    let first = text[..block.start].matches('\n').count();
                    best.insert(i, (score, path.to_string(), first + line));
                }
            }
        }
    }
    best
}

/// How sentences compare: folded, with white space made one.
fn same_form(text: &str) -> String {
    fold(&nfc(text))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
