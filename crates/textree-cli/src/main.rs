//! `textree`: look at what Textree reads from a folder of Markdown documents.
//!
//! * `textree graph <folder> [--json]` — documents, links, tags, broken links and orphans.
//! * `textree check <folder>` — list broken links; the exit code is 1 when there are any.
//! * `textree find <folder> <words>`, `textree read <folder> <path>`, `textree related <folder>
//!   <path>`, `textree tree <folder>` and `textree prepare <folder> <file>` — look things up, with
//!   the answer, as one line of JSON, kept within `--max-tokens`.
//! * `textree compare <folder> <plan> <file>` — hold a text against a saved plan that files it: which
//!   of its sentences are not there, and which the plan adds.
//! * `textree move <folder> <from> <to>` and `textree delete <folder> <path>` — plan a change
//!   (and with `--apply` make it); links are rewritten so that they keep meaning what they meant.
//! * `textree split <folder> <doc>` and `textree merge <folder> <into> <from>...` — turn one
//!   document into a folder of documents, one per section, or the other way round.
//! * `textree add <folder> <path> <file>` and `textree replace <folder> <path> <file>` — add a
//!   document, or replace the text of one, with the text of a file (`-` reads standard input).
//! * `textree apply <folder> <plan>` — apply a plan that was saved with `--plan`.
//!
//! This is an observation and test tool, not a published product.

mod edit;

use std::collections::BTreeMap;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use serde_json::json;
use textree::look;
use textree::path::dir_of;
use textree::{build_graph, Graph};
use textree_folder::FolderStore;

#[derive(Parser)]
#[command(
    name = "textree",
    version,
    about = "Look at what Textree reads from a folder of Markdown documents"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show the documents, links, tags, broken links and orphans of a folder
    Graph {
        /// The folder to read
        folder: String,
        /// Print the full relation graph, with positions, as JSON
        #[arg(long)]
        json: bool,
    },
    /// List broken links; exits with 1 when there are any
    Check {
        /// The folder to read
        folder: String,
    },
    /// Find the sections that use some words, best first (JSON)
    Find {
        /// The folder to read
        folder: String,
        /// The words to look for
        query: String,
        /// Only documents in this folder, relative to the folder
        #[arg(long)]
        path: Option<String>,
        /// Only documents with this tag, or one under it
        #[arg(long)]
        tag: Option<String>,
        /// Leave out this many of the best
        #[arg(long)]
        skip: Option<usize>,
        /// Estimated tokens the answer may take
        #[arg(long, default_value_t = 3000, value_name = "N")]
        max_tokens: usize,
    },
    /// Read a document, or a section of it, a page at a time (JSON)
    Read {
        /// The folder to read
        folder: String,
        /// The document, relative to the folder
        path: String,
        /// Only the section under this heading
        #[arg(long)]
        section: Option<String>,
        /// Only the section this line is in
        #[arg(long)]
        line: Option<usize>,
        /// The `next` of an earlier page
        #[arg(long)]
        next: Option<String>,
        /// Estimated tokens the answer may take
        #[arg(long, default_value_t = 6000, value_name = "N")]
        max_tokens: usize,
    },
    /// Show what is related to a document, and why (JSON)
    Related {
        /// The folder to read
        folder: String,
        /// The document, relative to the folder
        path: String,
        /// Only the section under this heading
        #[arg(long)]
        section: Option<String>,
        /// Leave out this many of the closest
        #[arg(long)]
        skip: Option<usize>,
        /// Estimated tokens the answer may take
        #[arg(long, default_value_t = 3000, value_name = "N")]
        max_tokens: usize,
    },
    /// Show the hierarchy of folders and documents, with what does not fit folded (JSON)
    Tree {
        /// The folder to read
        folder: String,
        /// Start at this folder, relative to the folder
        #[arg(long)]
        path: Option<String>,
        /// How many levels of folders to open
        #[arg(long)]
        depth: Option<usize>,
        /// Leave out this many of what is directly in the folder
        #[arg(long)]
        skip: Option<usize>,
        /// Estimated tokens the answer may take; everything when left out
        #[arg(long, value_name = "N")]
        max_tokens: Option<usize>,
    },
    /// Show what the folder already holds about the text of a file (JSON)
    Prepare {
        /// The folder to read
        folder: String,
        /// A file with the new text (`-` reads standard input)
        #[arg(value_name = "FILE")]
        text: String,
        /// Estimated tokens the answer may take
        #[arg(long, default_value_t = 4000, value_name = "N")]
        max_tokens: usize,
    },
    /// Hold the text of a file against a plan saved with --plan: what is missing, what is added (JSON)
    Compare {
        /// The folder the plan was made for
        folder: String,
        /// The saved plan
        plan: String,
        /// A file with the text the plan files (`-` reads standard input)
        #[arg(value_name = "FILE")]
        source: String,
        /// Estimated tokens the answer may take
        #[arg(long, default_value_t = 4000, value_name = "N")]
        max_tokens: usize,
    },
    /// Show what is wide, deep, long or said more than once, largest first (JSON)
    Review {
        /// The folder to read
        folder: String,
        /// Only this folder, relative to the folder
        #[arg(long)]
        path: Option<String>,
        /// Only one measure: wide, deep, long or repeated
        #[arg(long)]
        measure: Option<String>,
        /// Only folders with more than this many documents and folders directly in them
        #[arg(long, value_name = "N")]
        over_children: Option<usize>,
        /// Only documents whose path has more than this many pieces
        #[arg(long, value_name = "N")]
        over_depth: Option<usize>,
        /// Only documents with more than this many characters
        #[arg(long, value_name = "N")]
        over_chars: Option<usize>,
        /// Only texts of which more than this many characters are there again
        #[arg(long, value_name = "N")]
        over_repeated: Option<usize>,
        /// Leave out this many of the largest (with --measure)
        #[arg(long)]
        skip: Option<usize>,
        /// Estimated tokens the answer may take
        #[arg(long, default_value_t = 3000, value_name = "N")]
        max_tokens: usize,
    },
    /// Move or rename a document, an asset or a folder; shows the plan, writes with --apply
    Move {
        /// The folder to work in
        folder: String,
        /// What to move, relative to the folder
        from: String,
        /// Its new full path, relative to the folder
        to: String,
        #[command(flatten)]
        opts: edit::Options,
    },
    /// Delete a document, an asset or a folder; shows the plan, writes with --apply
    Delete {
        /// The folder to work in
        folder: String,
        /// What to delete, relative to the folder
        path: String,
        /// Allow links to the deleted things to be left pointing at nothing
        #[arg(long)]
        break_links: bool,
        #[command(flatten)]
        opts: edit::Options,
    },
    /// Split a document into a folder of documents, one per section; shows the plan, writes with --apply
    Split {
        /// The folder to work in
        folder: String,
        /// The document to split, relative to the folder
        path: String,
        /// The heading level to split at
        #[arg(long, default_value_t = 2, value_name = "N")]
        level: u8,
        #[command(flatten)]
        opts: edit::Options,
    },
    /// Merge documents into another one as sections; shows the plan, writes with --apply
    Merge {
        /// The folder to work in
        folder: String,
        /// The document that receives the others
        into: String,
        /// The documents to merge in, in the order of their sections
        #[arg(required = true)]
        from: Vec<String>,
        #[command(flatten)]
        opts: edit::Options,
    },
    /// Add a document with the text of a file; shows the plan, writes with --apply
    Add {
        /// The folder to work in
        folder: String,
        /// The new document, relative to the folder
        path: String,
        /// A file with its text (`-` reads standard input)
        #[arg(value_name = "FILE")]
        content: String,
        #[command(flatten)]
        opts: edit::Options,
    },
    /// Replace the text of a document with the text of a file; shows the plan, writes with --apply
    Replace {
        /// The folder to work in
        folder: String,
        /// The document, relative to the folder
        path: String,
        /// A file with its new text (`-` reads standard input)
        #[arg(value_name = "FILE")]
        content: String,
        #[command(flatten)]
        opts: edit::Options,
    },
    /// Add the text of a file at the end of a document; shows the plan, writes with --apply
    Append {
        /// The folder to work in
        folder: String,
        /// The document, relative to the folder
        path: String,
        /// A file with the text to add (`-` reads standard input)
        #[arg(value_name = "FILE")]
        content: String,
        #[command(flatten)]
        opts: edit::Options,
    },
    /// Replace the body of one section (under a heading) with the text of a file; shows the plan,
    /// writes with --apply
    EditSection {
        /// The folder to work in
        folder: String,
        /// The document, relative to the folder
        path: String,
        /// The heading's text, as written (without the `#` marks)
        heading: String,
        /// A file with the section's new body (`-` reads standard input)
        #[arg(value_name = "FILE")]
        content: String,
        #[command(flatten)]
        opts: edit::Options,
    },
    /// Tell where links from outside the folder have to point once a saved plan is applied
    Follow {
        /// The folder the plan was made for
        folder: String,
        /// The saved plan
        plan: String,
        /// What the links name: `path` or `path#heading`
        #[arg(required = true)]
        links: Vec<String>,
    },
    /// Apply a plan saved with --plan; refuses when the folder changed since
    Apply {
        /// The folder the plan was made for
        folder: String,
        /// The saved plan
        plan: String,
        /// Leave this document or folder as it is: refuse a plan that changes it (may be repeated)
        #[arg(long, value_name = "PATH")]
        keep: Vec<String>,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Command::Graph { folder, json } => {
            let graph = match load(&folder) {
                Ok(graph) => graph,
                Err(code) => return code,
            };
            warn_errors(&graph);
            if json {
                match serde_json::to_string_pretty(&graph) {
                    Ok(text) => println!("{text}"),
                    Err(e) => {
                        eprintln!("error: {e}");
                        return ExitCode::from(2);
                    }
                }
            } else {
                print_summary(&folder, &graph);
            }
            ExitCode::SUCCESS
        }
        Command::Check { folder } => {
            let graph = match load(&folder) {
                Ok(graph) => graph,
                Err(code) => return code,
            };
            warn_errors(&graph);
            for b in &graph.broken {
                println!("{}:{}: broken link {}", b.from, b.line, b.link);
            }
            if graph.broken.is_empty() {
                println!("no broken links");
            }
            if graph.broken.is_empty() && graph.errors.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Command::Find {
            folder,
            query,
            path,
            tag,
            skip,
            max_tokens,
        } => look_up(
            &folder,
            "find",
            json!({"query": query, "path": path, "tag": tag, "skip": skip, "max_tokens": max_tokens}),
        ),
        Command::Read {
            folder,
            path,
            section,
            line,
            next,
            max_tokens,
        } => look_up(
            &folder,
            "read",
            json!({"path": path, "section": section, "line": line, "next": next, "max_tokens": max_tokens}),
        ),
        Command::Related {
            folder,
            path,
            section,
            skip,
            max_tokens,
        } => look_up(
            &folder,
            "related",
            json!({"path": path, "section": section, "skip": skip, "max_tokens": max_tokens}),
        ),
        Command::Tree {
            folder,
            path,
            depth,
            skip,
            max_tokens,
        } => look_up(
            &folder,
            "tree",
            json!({"path": path, "depth": depth, "skip": skip, "max_tokens": max_tokens}),
        ),
        Command::Prepare {
            folder,
            text,
            max_tokens,
        } => match edit::read_text(&text) {
            Ok(text) => look_up(
                &folder,
                "prepare",
                json!({"text": text, "max_tokens": max_tokens}),
            ),
            Err(code) => code,
        },
        Command::Compare {
            folder,
            plan,
            source,
            max_tokens,
        } => match edit::saved_plan(&plan).and_then(|p| Ok((p, edit::read_text(&source)?))) {
            Ok((plan, source)) => look_up(
                &folder,
                "compare",
                json!({"plan": plan, "source": source, "max_tokens": max_tokens}),
            ),
            Err(code) => code,
        },
        Command::Review {
            folder,
            path,
            measure,
            over_children,
            over_depth,
            over_chars,
            over_repeated,
            skip,
            max_tokens,
        } => look_up(
            &folder,
            "review",
            json!({
                "path": path, "measure": measure, "over_children": over_children,
                "over_depth": over_depth, "over_chars": over_chars, "over_repeated": over_repeated,
                "skip": skip, "max_tokens": max_tokens,
            }),
        ),
        Command::Move {
            folder,
            from,
            to,
            opts,
        } => edit::run(&folder, textree::Op::Move { from, to }, false, &opts),
        Command::Delete {
            folder,
            path,
            break_links,
            opts,
        } => edit::run(&folder, textree::Op::Delete { path }, break_links, &opts),
        Command::Split {
            folder,
            path,
            level,
            opts,
        } => edit::run(&folder, textree::Op::Split { path, level }, false, &opts),
        Command::Merge {
            folder,
            into,
            from,
            opts,
        } => edit::run(&folder, textree::Op::Merge { into, from }, false, &opts),
        Command::Add {
            folder,
            path,
            content,
            opts,
        } => match edit::read_text(&content) {
            Ok(content) => edit::run(&folder, textree::Op::Add { path, content }, false, &opts),
            Err(code) => code,
        },
        Command::Replace {
            folder,
            path,
            content,
            opts,
        } => match edit::read_text(&content) {
            Ok(content) => edit::run(
                &folder,
                textree::Op::Replace { path, content },
                false,
                &opts,
            ),
            Err(code) => code,
        },
        Command::Append {
            folder,
            path,
            content,
            opts,
        } => match edit::read_text(&content) {
            Ok(content) => edit::run(&folder, textree::Op::Append { path, content }, false, &opts),
            Err(code) => code,
        },
        Command::EditSection {
            folder,
            path,
            heading,
            content,
            opts,
        } => match edit::read_text(&content) {
            Ok(content) => edit::run(
                &folder,
                textree::Op::EditSection {
                    path,
                    heading,
                    content,
                },
                false,
                &opts,
            ),
            Err(code) => code,
        },
        Command::Follow {
            folder,
            plan,
            links,
        } => edit::follow(&folder, &plan, &links),
        Command::Apply { folder, plan, keep } => edit::apply_saved(&folder, &plan, &keep),
    }
}

fn load(folder: &str) -> Result<Graph, ExitCode> {
    match FolderStore::open(folder) {
        Ok(store) => Ok(build_graph(&store)),
        Err(message) => {
            eprintln!("error: {message}");
            Err(ExitCode::from(2))
        }
    }
}

fn warn_errors(graph: &Graph) {
    for e in &graph.errors {
        eprintln!("warning: {}: {}", e.path, e.message);
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn print_summary(folder: &str, graph: &Graph) {
    let shown = if folder.ends_with('/') {
        folder.to_string()
    } else {
        format!("{folder}/")
    };
    let mut head = format!(
        "{shown}  {}",
        plural(graph.documents.len(), "document", "documents")
    );
    if !graph.assets.is_empty() {
        head.push_str(&format!(
            " ({})",
            plural(graph.assets.len(), "asset", "assets")
        ));
    }
    println!("{head}\n");

    let resolved = graph.links.iter().filter(|l| l.to.is_some()).count();
    println!(
        "links    {resolved} resolved · {} broken",
        graph.broken.len()
    );

    if graph.tags.is_empty() {
        println!("tags     none");
    } else {
        let mut tags: Vec<(&String, usize)> =
            graph.tags.iter().map(|(t, d)| (t, d.len())).collect();
        tags.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        let mut parts: Vec<String> = tags
            .iter()
            .take(8)
            .map(|(t, n)| format!("{t} ({n})"))
            .collect();
        if tags.len() > 8 {
            parts.push(format!("… {} more", tags.len() - 8));
        }
        println!("tags     {}", parts.join(" · "));
    }

    if !graph.broken.is_empty() {
        print_list(
            "broken   ",
            graph
                .broken
                .iter()
                .map(|b| format!("{}:{}  {}", b.from, b.line, b.link))
                .collect(),
            10,
        );
    }
    print_list("orphans  ", graph.orphans.clone(), 10);

    // Names that more than one document carry: say which one each link was given.
    let mut notes: BTreeMap<(String, usize), (String, String, String)> = BTreeMap::new();
    for l in graph.links.iter().filter(|l| !l.alternatives.is_empty()) {
        if let Some(to) = &l.to {
            let reason = if dir_of(&l.from) == dir_of(to) {
                "same folder"
            } else {
                "nearest"
            };
            notes.insert(
                (l.from.clone(), l.range.start),
                (l.link.clone(), to.clone(), reason.to_string()),
            );
        }
    }
    let total = notes.len();
    for ((from, _), (link, to, reason)) in notes.into_iter().take(5) {
        let name = name_of_link(&link);
        let count = graph
            .links
            .iter()
            .find(|l| l.from == from && l.link == link)
            .map_or(2, |l| l.alternatives.len() + 1);
        println!("\nnote: {count} documents are named \"{name}\".\n  {link} in {from}\n  -> {to} ({reason})");
    }
    if total > 5 {
        println!("\n… and {} more notes", total - 5);
    }
}

fn print_list(label: &str, items: Vec<String>, limit: usize) {
    if items.is_empty() {
        println!("{label}none");
        return;
    }
    let pad = " ".repeat(label.len());
    for (i, item) in items.iter().take(limit).enumerate() {
        println!("{}{item}", if i == 0 { label } else { pad.as_str() });
    }
    if items.len() > limit {
        println!("{pad}… and {} more", items.len() - limit);
    }
}

/// The name a wiki link asks for, from the link as written.
fn name_of_link(link: &str) -> String {
    let inner = link
        .trim_start_matches('!')
        .trim_start_matches("[[")
        .trim_end_matches("]]");
    let end = inner.find(['|', '#']).unwrap_or(inner.len());
    let name = inner[..end].trim();
    name.rsplit('/')
        .next()
        .unwrap_or(name)
        .trim_end_matches(".md")
        .to_string()
}

fn look_up(folder: &str, op: &str, args: serde_json::Value) -> ExitCode {
    let answer = FolderStore::open(folder)
        .map_err(textree::request::Failure::usage)
        .and_then(|store| look::answer(&store, op, &args));
    match answer {
        Ok(answer) => {
            println!("{answer}");
            ExitCode::SUCCESS
        }
        Err(failure) => {
            eprint!("{}", failure.text());
            ExitCode::from(failure.exit_code())
        }
    }
}
