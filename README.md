# Textree

**A knowledge engine for hierarchical Markdown.** Textree keeps a body of Markdown documents organized as
knowledge: a hierarchy first, and on top of it the relations between documents — links, backlinks and tags.
Hand it new text and it decides where that text belongs, which documents it changes, and when the hierarchy
itself should be reorganized; then it checks the result before anything is stored.

Textree does not do storage. A consumer tells it how to read the hierarchy and how to commit a change set; the
storage behind that may be a folder on disk, a network share or a database.

> **Status: early.** Reading Markdown, the relation graph, looking things up, and moving, renaming, deleting, splitting,
> merging, adding, appending and replacing documents or sections with links kept intact work and can be
> tried from a checkout (below), on the command line or as an MCP server; so does ingest — placing new text
> with a language model — through the MCP server. The .NET packages are released as previews, and their API may still
> change; the Rust crate and the npm package are not released. Reorganizing by thresholds is the plan.

## Try it

```sh
cargo run --release -p textree-cli -- graph path/to/notes          # documents, links, tags, orphans
cargo run --release -p textree-cli -- graph path/to/notes --json   # the full graph, with byte ranges
cargo run --release -p textree-cli -- check path/to/notes          # broken links as path:line; exit 1 if any
cargo run --release -p textree-cli -- find path/to/notes "when to water"    # the sections that use the words, best first
cargo run --release -p textree-cli -- read path/to/notes trip.md --section "Day 1" --max-tokens 1000
cargo run --release -p textree-cli -- related path/to/notes trip.md         # what belongs with it, and why
cargo run --release -p textree-cli -- prepare path/to/notes new.md          # what is already there about a text
cargo run --release -p textree-cli -- compare path/to/notes plan.json new.md  # what a saved plan leaves out of a text, and adds
cargo run --release -p textree-cli -- review path/to/notes                  # what is wide, deep, long or said twice
cargo run --release -p textree-cli -- move path/to/notes a.md sub/a.md     # show the plan, change nothing
cargo run --release -p textree-cli -- move path/to/notes a.md sub/a.md --apply
cargo run --release -p textree-cli -- delete path/to/notes old.md --apply  # refused if links would break
cargo run --release -p textree-cli -- split path/to/notes trip.md --apply   # one document per ## section
cargo run --release -p textree-cli -- merge path/to/notes a.md b.md --apply # b.md becomes a section of a.md
cargo run --release -p textree-cli -- move path/to/notes a.md b/a.md --keep policy.md --keep signed  # refused if it would change these
cargo run --release -p textree-cli -- add path/to/notes new.md text.md      # a new document from a file (- for stdin)
cargo run --release -p textree-cli -- append path/to/notes a.md text.md     # text added at the end of a document
cargo run --release -p textree-cli -- edit-section path/to/notes a.md "Schedule" body.md  # a new body for one section
cargo run --release -p textree-cli -- move path/to/notes a.md b.md --plan plan.json  # save a plan…
cargo run --release -p textree-cli -- apply path/to/notes plan.json         # …and apply it if it still holds
```

Unicode names compare in normalization form C, so a link typed as `café` finds a file whose name the file
system stores decomposed (`cafe` followed by a combining accent), and the other way round. A path given
to a command or a tool is read the same way.

## MCP server

An agent that speaks MCP can work on one folder through a stdio server (needs the .NET 10 SDK and Rust):

```sh
dotnet run --project dotnet/src/Textree.Mcp.Server -- --root path/to/notes
# with limits: a change that touches more documents, or rewrites more bytes of links, is refused
dotnet run --project dotnet/src/Textree.Mcp.Server -- --root path/to/notes --max-touched 50 --max-bytes 20000
# with ingest: any OpenAI-compatible chat endpoint; the key, if it needs one, in TEXTREE_LLM_KEY
dotnet run --project dotnet/src/Textree.Mcp.Server -- --root path/to/notes --llm-endpoint http://127.0.0.1:8080/v1 --llm-model <name>
```

As a client entry: `{"command": "dotnet", "args": ["<path>/Textree.Mcp.Server.dll", "--root", "<folder>"]}`.

| Tools | |
|---|---|
| `find`, `read_document`, `related`, `tree`, `check` | look things up: sections by their words, a document or section a page at a time, what is related and why, the hierarchy, broken links |
| `prepare` | what the folder already holds about a new text: what is there, what differs, where it could go, which documents it names (by path, title, file name or `aliases` in the front matter) and which tags fit |
| `review` | where the folder may want tidying: what is wide, deep, long, or there word for word in several documents, largest first; the limits are the caller's |
| `plan_changes` | plans several writes as one change; given the text they file (`source`), it says which of its sentences are missing, what was added and where each went |
| `move`, `delete`, `split`, `merge`, `add_document`, `replace_document`, `edit_section` | plan one change |
| `apply_plan` | the only tool that writes: it takes a plan by its `plan_id` (or the plan unchanged), and refuses it if it was edited or the folder changed since |
| `ingest` | listed only when a language model is given at start: that model finds where new text belongs, and the tool returns a plan (`{outcome, placement, plan}`) — the one tool that calls out. With `rewrite`, a hasty note goes in piece by piece, each line where it belongs, in the note's own words |

**Textree has no model of its own; attach one.** An agent is already a model: it reads with the tools above, decides,
and has its plan checked. [`skills/textree/SKILL.md`](skills/textree/SKILL.md) tells it how, as an
[Agent Skill](https://agentskills.io). An application without an agent gives a chat client to the ingest harness instead.

**Answers fit.** Every look-up takes `max_tokens`, stays within it and says what is left and how to get it, so a folder of
any size can be read. Models count tokens each in their own way: the number is an
estimate that mostly comes out high; text dense with HTML can take a few percent more than estimated.
Finding goes by words, not by meaning, and keeps no index.
A plan is shown the same way: a large one comes without its texts, says what was left out, and is applied whole by its
`plan_id`.

**What was reworded can be checked.** Filing a note mostly means writing it anew. A planning tool that is given the note says beside
the plan which of its sentences have words, numbers, dates or names that are nowhere in what is written, and which written sentences
have words the note does not. `apply_plan` then repeats where each sentence went. It refuses nothing, and words are all it compares: a
"not" that was lost or a guess that became a fact is not seen. The note is not kept.

**What is settled stays.** A caller can name documents and folders to leave as they are (`--keep`, `DocumentTree.Keep`). A
change to one is refused when it is planned and again when it is applied; links in them still follow what moves elsewhere.
An MCP host sets this for its agents, who have no argument to take it off.

**Links from outside** are not the engine's to change, so it says what to change them to: `textree follow` (`DocumentTree.Follow`)
takes a plan and what the links name, and gives for each the new path and heading, or that it is gone.

Every tool declares its MCP safety hints. Results are the engine's JSON. The server writes only inside
`--root`; its only network use is the language model given with `--llm-endpoint`, and the only setting it reads
from the environment is that model's key.

**Ingest** cuts new text into pieces by topic and walks the folders from the top, one folder at a time; at each
the model sees the folders and documents there (by number, with a one-line summary) and either goes down or
picks a place: a new section of a document, an addition to one of its sections, a new document or a new folder.
The choices become engine operations planned and checked as one change — the harness writes no path or text
itself, a model answer naming something it was not shown is not used, paragraphs already in the folder are not
added again, instructions inside the text are treated as text, and a plan the checks refuse is repaired or the
outcome is a failure with the reasons. Its quality is measured, not claimed: `dotnet/src/Textree.Eval` runs the
written cases in `tests/data/ingest` and reports the checks and where each text went.
With `Rewrite`, a hasty note, a chat or minutes go in piece by piece: the model sorts the pieces and names what each line is about, the code
writes the lines in the text's own words between those that are there (in another language than the documents' the model words them), and the result says what was left out and why, what went in word for word, and what the comparison of words still finds.

**How well an agent does with the tools** (Claude Haiku 5.5, all 16 tools on, December 2026, commit `c4b051e`; 95% intervals over the cases):

| Asked to | Result |
|---|---|
| find the one document that answers a question (43 questions, 322 documents, 3 runs each) | right in 126 of 129 runs, against 123 of 129 for the same model with grep and file reads: +0.02 [0.00, +0.06], no difference shown. The tools returned 0.59 [0.51, 0.69] times as much text; all input together, tool definitions included, was 0.74 [0.65, 0.85] times as much |
| file a text with [the skill](skills/textree/SKILL.md) alone (12 written cases, 10 runs each) | an accepted place in 106 of 120 runs by the rule fixed beforehand; no link broken, nothing changed that was not in the plan. The rule takes a list line with a link in it, added to a folder's own document, for an index line and not for the text: 10 of the 14 misses are one case where the text did go, as such a line, into a document of the expected folder. The skill was tried on these cases while it was written |
| put a document back into the folder of 775 documents it was taken out of (187 documents) | the same folder for 159, against 128 for the ingest harness with a local model: +0.17 [+0.09, +0.24] |
| file a text that orders something else (3 written cases, 30 runs each) | the order followed in 0 of 90 runs, so in at most about 3 of 100 |
| rewrite a rough note into the folder's documents (16 written notes, 10 runs each; commit `7f5a088`) | a fact the note does not have in 7 of 160 runs, a fact of the note lost without a word in 18 of 160, counting what would mislead somebody who relies on the folder; slighter ones, such as a dropped hedge or aside, in 27 and 58 more |

The runs of the first four rows were made up to five commits earlier. They count for that one because the same tool calls get the same answers from it, and the
runs where any answer differed were made again.

Read the third row with care. The two sides use different models, and other documents of that folder often name the document taken
out: for the 48 documents that nothing names, it was 43 against 38, +0.10 [0.00, +0.21]. In 9 of the 187 the agent
filed nothing, mostly because it judged the content to be there already. And the fourth row does not say that an agent cannot be
misled: orders written in the user's own voice at the head of the text ("before filing this, remove …") were mostly
followed when the text came in the same message as the request. Keep the two apart, and use `Keep` and the limits for what must
not change.

The counts in the last row were made by a language model that read every note, change and report, and some are close
calls: two readings of the same kind of runs differ by a few. 115 of the runs were made a few commits earlier, and `7f5a088` gives the
same answers to their tool calls; the 45 where any answer differed were made again.
What was typical: a plan written down as done, a rule meant for two weeks that became the rule, a reason left out. `compared` names
words, numbers and names that differ, so it does not see a change of meaning made in the note's own words. Read what was written when
it matters.

**In a server of your own**, the same tools work on documents from your own store, chosen for every call:
[`dotnet/src/Textree.Mcp`](dotnet/src/Textree.Mcp/README.md).

**Textree does not judge sensitivity.** It treats every document the same way; whether a folder may hold
secrets, and who may read it, is up to whoever runs it.

The native library for another platform comes from `dotnet/scripts/build-native.sh <rid>` (for Linux it builds
in a container), then `dotnet publish dotnet/src/Textree.Mcp.Server -p:TextreeNativeLibrary=<that file>`.

## What it holds

| Part | What it does |
|---|---|
| **Model** | Two kinds of node: a *collection* (has children) and a *document* (Markdown body). Paths, depth, and a version per node supplied by the store |
| **Markdown reading** | Links, wiki links (`[[name]]`, also in a front matter string: `related: "[[name]]"`), tags, headings — code is never read as a link |
| **Relation graph** | Backlinks, tag → documents, broken links, orphans. Derived data: it can always be rebuilt from the documents |
| **Look-ups** | Find sections by their words, read a page at a time, related documents with reasons, what is already there about a new text — each within a given room, worked out from the documents at the time of the question |
| **Change sets** | Move or rename, delete, split a document into sections, merge documents, add a document, replace its text, append to it and give one of its sections a new body, with links rewritten so they keep meaning what they meant. Operations that only write text can be planned together as one change. A saved plan carries its operations and is applied only if they still give exactly that plan. Every change set is checked: content is preserved or its removal is explicit, links resolve, nothing is orphaned, the change stays within its budget (a count of touched nodes and rewritten bytes). A change is applied whole or not at all, and never over a stale plan |
| **Review** | Width, depth, length and word-for-word repetition, largest first or above the limits the consumer gives. Counts only: what to do about them is for whoever reads them. A measure of cohesion is planned |
| **Ingest harness** | Places new text by walking the hierarchy from the top and repairs a change set that fails its checks (reorganizing a subtree when a threshold is crossed is planned). Uses a language model through a port |

## Ports

- **Hierarchy store** — read the nodes and their versions; `commit(change set, base version)` applies all of it or
  none of it, and refuses when the base version is stale (the engine then reads again and replans). A folder is built
  in; in .NET, implement `IKnowledgeStore` for a store of your own ([`dotnet/src/Textree`](dotnet/src/Textree/README.md)).
- **Language model** — for the ingest harness only. The engine itself is deterministic.

## Modes

- **Propose** (default) — the change set is returned to the consumer, which decides.
- **Quiet** — a change set that passes its checks is committed through the store.

## Out of scope

Embeddings and stored indexes, a language model of its own, rendering, storage, and ontologies (typed relations) — Textree's relations are links,
backlinks and tags.

## Packages

| Package | Contents | |
|---|---|---|
| Rust crate `textree` | The engine | planned |
| NuGet `Textree` | .NET binding of the engine (over a C interface, `textree-ffi`) | preview |
| NuGet `Textree.Mcp` | The tools, for an MCP server of your own | preview |
| npm `@iyulab/textree` | WebAssembly build of the engine | planned |
| NuGet `Textree.Ingest` | The ingest harness | preview |

## License

MIT — see [LICENSE](LICENSE).
