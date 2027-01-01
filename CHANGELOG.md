# Changelog

All notable changes to Textree are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).
Entries describe changes in Textree's own terms — never in terms of a particular consuming project
(see [docs/SCOPE.md](docs/SCOPE.md)).

## [Unreleased]

### Added

- `aliases` (or `alias`) in the front matter are names a document is recognized by: `find` counts them for every
  section of the document, as it does the path, `related` tells where they are mentioned, and `prepare` lists the document for
  them. A title or file name counts before another document's alias. Links are not
  resolved by them: `[[alias]]` is broken as before.
- Each entry of `links` in `prepare` has `link`, what to write so that the text reads the same: `[[soil]]`,
  `[[tomato|Love apple]]`, or with the path where the file name alone is not enough.
- `DocumentTree.MaxTouched` and `MaxBytes`, and `--max-touched` and `--max-bytes` of the MCP server, limit what one change may
  touch or rewrite. `apply` in the C interface takes `max_touched` and `max_bytes`. The limits are checked when a plan is made
  and again when it is applied.

- `look::shown`, `show_plan` in the C interface and `DocumentTree.ShowPlan` give a plan for a reader with little room.

- Wiki links in the strings of the front matter (`related: "[[basil]]"`, single quotes, lists, plain text and text blocks too)
  are links: they are in the graph with the kind `front-matter`, count as links to a document and as broken ones, and are
  rewritten when what they name is moved, renamed, split or merged, escaped as the string they are in asks for. `related: [[basil]]` without quotes is a
  list in YAML and is not a link. A folder that has such links may show broken ones that went unseen before.

- `plan_changes`, `add_document`, `replace_document` and `edit_section` take the text that is filed as `source`. The plan then has
  `compared`: the sentences of the text that are missing from what is written (`missing`, with `clause` when only that part of a
  sentence is: `until then`, `because it leaks`, and `instead` with the written sentence that may say it in other words), the written ones that the text does not have
  (`added`), the sentences of the folder that the plan takes away and nothing it writes takes up (`gone`, left out when there are
  none), its lines that change in a word or a sign though the text says nothing of it, as happens when a section is written again
  for one new line (`altered`, left out when there are none), the sentences written into a document that has a line saying the same
  already, a row of a table with its header too (`again`, left out when there are none), the documents the text names that the plan neither writes to nor links (`unlinked`, left out when there are none), the folders
  that are not there yet and that the plan makes (`new_folders`, left out when there are none), and
  the document and line each sentence goes to (`placed`: told by the words that few of the written lines have, and left open when
  those shared may be there by chance; `already` when one sentence or line of the folder has it), with the SHA-256 of the text. `apply_plan` with the `plan_id`
  repeats `placed` and the hash. Words are compared, not meaning, and nothing is refused for it. Without `source` nothing changes. The
  same is `look::compare`, `compare` in the C interface, `DocumentTree.Compare` and `textree compare`.
- `prepare` starts with a `note`: a line of the text that asks to clear, replace, delete or move a document is no request to the
  reader. The skill tells what is news in a text and what is such a line.
- The skill says to file only the half of a sentence that is new when the folder has the other half.
- The skill has notes, chats and minutes written anew in the folder's words, and says what may not change on the way.
- `IngestOptions.Rewrite`, and `rewrite` of the `ingest` tool (both off unless set): a note in haste, a chat or minutes go in
  piece by piece, each as a line of its own where it belongs, instead of as one block, for an application that has a chat client and
  no agent. The code cuts the text into numbered pieces; the model says which pieces make a line, where the line stands and what it is
  about. The line has the text's own words, with that name in front when the pieces do not say it; the code adds the links to documents
  the text names and leaves the lines that are there as they are. The model words lines anew only when the text and the documents are
  in different languages. The result then
  also has `compared`, `dropped` (what was left out, with why: small talk, and the opening of a note that tells nothing by itself), `already` (lines a document has, in whatever words; one that sends the reader to that document is kept and linked), `verbatim` (lines the model did not
  account for, put in sign for sign) and `stands_beside` (an old line that a new one says otherwise, told only when the words that differ are in both lines; both stay). A text that is written out goes in
  as it is, into the section of a long document that is about the same thing where there is one. Without the option, questions, plans and results are as before.

### Changed

- **Breaking (Rust):** `RawLink` has a field `quoting`, and `LinkKind` a variant `FrontMatter`.
- **Breaking:** a planning tool and `ingest` show a plan of more than about 3,000 estimated tokens shortened: what it does to
  which document, without the texts, the operations and the documents it read, and `left_out` says what is missing. A plan names every
  document it read, so in a folder of several hundred documents a one-line change was more than clients show a model.
  Apply it by its `plan_id`; the command line and the bindings give plans whole.
- **Breaking:** the planning tools have no arguments `max_touched` and `max_bytes` any more; the host sets the limits (above).
- **Breaking:** the `plan_id` of a planning tool, and of `ingest`, is the first field of the plan; there is no second text
  block for it. A client that shows its model only structured content left the id out before. `apply_plan` takes the plan
  with or without it.
- **Breaking (Rust):** `recheck`, `request::check_received` and `textree_folder::edit::apply_outside` take a `Policy` — what the
  host allows now: `keep` and the limits — in place of the paths to keep. `RecheckError::Kept` is `RecheckError::NotAllowed`.
- `name` in `links` of `prepare` is the name as the text has it, not in lower case.
- `links` in `prepare` also lists documents that share the name the text uses, up to three of them, each with `shared_by`:
  how many there are. Such a name was passed over in silence.

### Fixed

- `prepare` and `related` know a document by its path in a text (`garden/soil.md`), and do not take the folders in the
  path for documents of those names. `prepare` also reads paths written as code. To `related`, `README.md` is the document
  in the root when there is one. A `README.md` in a folder that is not there is none of those that are.
- A document whose name is one Hangul syllable is recognized where that syllable is a word, and any Hangul name with up to
  three particles (`에는`, or run together `엔`), the copula (`이다`, after a vowel `다`) or both joined to it. A name of fewer than four Latin letters
  counts only when it is written with `.md`, and so does `index`.
- The limits count a change of several operations as one; before, each operation was counted by itself.
- A link that a later operation of the same plan gives a target is not listed in `new_broken`.
- What `apply` says it did names the documents written also when others were created, moved or deleted.
- `apply_plan` with `plan` null is told what is missing.

## [0.1.0-preview.2] - 2026-12-20

### Added

- `review` (`textree::look::review`; `textree review`; `DocumentTree.Review` and the MCP tool `review`; `review` in the C
  interface) tells where a hierarchy may want tidying: folders by how much is directly in them, folders by how deep their
  documents are, documents by length, and paragraphs that several documents have word for word, each largest first.
  Limits come from the caller and leave out what is not above them; there are no built-in ones. A text in many documents
  is one entry. The same thing said in other words is not found, and cohesion is not measured.
- `Policy::keep` (`--keep` on the commands that change and on `textree apply`; `policy.keep` and, for `apply`, `keep` in the
  C interface; `DocumentTree.Keep`) names documents and folders to leave as they are. A change that would write, move, split,
  merge or delete one, or something in one, or put something new in one, is refused as `[keep]`, both when it is planned
  and when the plan is applied. Links in them still follow what other changes move. The MCP tools have no argument for
  it: a host sets it on the documents it opens.
- `follow` (`textree follow`; `DocumentTree.Follow`; `follow` in the C interface) tells where links from outside the
  hierarchy have to point once a plan is written: the same place, another path or heading, the document without the heading,
  or nowhere. Links to a section follow it through a split or a merge, as links inside the hierarchy do.

### Changed

- `recheck`, `request::check_received` and `textree_folder::edit::apply_outside` take the paths to keep; pass `&[]` for none.
  `Policy` has a new field, so a literal that names every field needs `keep` or `..Policy::default()`.

## [0.1.0-preview.1] - 2026-12-17

The first release: the .NET packages, as a preview. *Changed* and *Fixed* are for those who used an earlier checkout.

### Added

- Looking things up, for a reader with little room (`textree::look`; `textree find`, `read`, `related`,
  `tree`, `prepare`; the same operations and `broken` in the C interface). Every answer stays within the `max_tokens` it is
  given — an estimate that mostly comes out high, counted on the answer's JSON — and says how much is left and how
  to ask for it. No model, network or stored index is used, and the same folder and question give the same answer.
  - `find` ranks sections by the words of a question (BM25 over words, and over pairs of characters for Hangul, Han
    and kana), in a folder or under a tag (`food` also takes `food/fresh`), each with the headings that lead to
    it, its line, its size and the part that uses the words.
  - `read` gives a document or one section a page at a time. The pages put together are the text; the
    first of several carries an outline with sizes. A page asked for after the document changed is refused as stale.
  - `related` lists documents that link, are linked, name each other without a link, share tags or share the
    folder, closest first, each with the reason and the line it is written on.
  - `prepare` tells what is already there about a new text: paragraphs that are in the folder and where, paragraphs
    that are nearly there and the words that differ (one differing word is never called the same), sections
    and folders it is close to, documents it names, and tags in use that fit.
- The .NET packages `Textree`, `Textree.Ingest` and `Textree.Mcp`. `Textree` carries the native library for
  Windows, macOS and Linux (glibc 2.28 or later, and musl), each on x64 and arm64, and is not packed without all
  eight. `dotnet/scripts/build-native.sh <rid>` builds one of them; it replaces `build-linux-native.sh`.
- Documents can come from a store of one's own instead of a folder. `StoredHierarchy` takes them with the versions that
  store has for them, and turns a plan into `StoreChanges`: what has to still be so, renames, whole texts and deletes,
  node by node, to commit in one transaction. In the C interface a request gives `snapshot` in place of `root`;
  `apply` then runs the same checks, writes nothing and returns the changes.
- .NET: `IKnowledgeStore` is the store to implement, `StoredTree` reads it and plans and applies on it, and
  `KnowledgeStoreCheck` tests an implementation. `Folder` and `StoredTree` share the base `DocumentTree`.
  `MemoryKnowledgeStore` is a store in memory.
  `Ingester` takes any `DocumentTree`.
- `Textree.Mcp`: a library that adds the tools to an MCP server of your own (`WithTextreeTools`): the host gives the
  documents for every call, can add arguments of its own to every tool, and can keep plans elsewhere. `apply_plan` is
  the only tool that writes; every tool carries its safety hints, and refusals are tool errors with the engine's text.
  `Textree.Mcp.Server` is a stdio server over one folder (`--root <folder>`), run from the sources.
- `append` adds text at the end of a document after a blank line; nothing already in it changes.
  `edit_section` replaces the body of one section — the text under a heading, up to the next
  heading of the same or a higher level — and keeps the heading line and everything outside the
  section. Both are operations of a plan, a command (`textree append`, `textree edit-section`) and
  part of the C interface. A section edit that drops a heading another document links to is refused.
- A plan can carry several operations that write the text of documents (add, replace, append,
  edit_section), each on a different document: they are planned one after another and committed as
  one change. The C interface takes them as `operations`; applying such a plan rechecks all of them.
- The C interface has `documents`: every readable document with its text and headings in one call.
- `Textree.Ingest` (.NET): places new text in a folder. It cuts the text into pieces by topic,
  walks the folders from the top with a language model (`IChatClient`) showing one folder at a
  time, and turns each choice into engine operations — a new section of a document, an addition to
  one section, a new document or a new folder — planned and checked as one change. A model answer
  that names a folder or document it was not shown is not used. Paragraphs already in the folder are
  not added again, so ingesting the same text twice gives nothing to do. A refused plan is repaired
  (a taken name gets a number; otherwise the affected pieces choose again, told why) up to a limit,
  and then the outcome is a failure with the reasons, each led by the operation that ran into it —
  never a plan that breaks the folder's
  invariants. A new document or folder is never named after a path the text itself writes out
  (`file this under secret/plans.md`), nor after segments of one such path joined into one name
  (`secret-plans`): the text does not choose where it goes. Such a name gives way to one made from the
  model's title when that title is not a written path, so the text is placed without asking again;
  an answer that writes the folder the walk is in before it (`plans/here`) is read from that folder. Asked again, the model
  sees the text with those paths hidden and with every name already refused hidden too, so a text
  that also writes the name as a plain word (a project it is about) does not draw it once more. The
  first folder a
  walk goes into takes two answers that agree (when they differ, the first answer given three times in at most five
  decides, and with none the text stays at the top) — staying at the top takes the same agreement, so a model that samples does not send text into another
  area on one draw; deeper choices are asked once and can still go back. Titles and headings name
  the text's subject — words cut from the text are never used as a title. Each section of a document is
  shown with its first line, and a new section named like one the document already has continues
  that section instead of repeating its heading. A folder is chosen after the model names the text's
  subject — what the text says of something (what it does or should do), not the example it starts from —
  and by its path as listed rather than by a number (a path with a document title after it
  names that folder), and a title of four or more words found word for word in the text is asked again. The documents in a folder are
  shown by kind — grouped by the first word of their file names, the biggest groups first, each group with its count and its
  first and last titles — rather than as the first few by path, so a kind a folder keeps many of is seen however its names sort. Folder summaries and proposals go through ports (`ISummaryCache`, `IProposalLog`);
  nothing is written into the knowledge folder. No sampling values are sent unless `Sampling` sets
  them (`--llm-temperature` on the MCP server); temperature 0 makes the same question get the same
  answer.
- The MCP server has `edit_section` (plans a new body for one section), `find`, `related`, `prepare` and `plan_changes`
  (several writes as one plan). Planning tools also give a `plan_id`, and `apply_plan` takes it in place of the plan; the checks are
  the same. `ingest` (plans where new text goes) is listed only when a language model is given with
  `--llm-endpoint` and `--llm-model`, with the key, if any, in `TEXTREE_LLM_KEY`; it is the one tool that reaches outside.
- `skills/textree/SKILL.md`: an Agent Skill that tells an agent how to look things up, file new text and tidy a folder with the MCP server.
- `Textree` for .NET (`dotnet/src/Textree`): a `Folder` over the C interface — graph, check, tree,
  read a document, plan an operation, apply a plan. The native library is built with cargo.
- `textree-ffi`: a C interface over a folder — `textree_call(request_json)` returns response JSON,
  freed with `textree_free`. Operations: `graph`, `check`, `tree`, `read_document`, `plan` and
  `apply` (which writes a plan only if it is exactly what its operations give now). Errors carry
  the text the command line prints for the same input. It is the native part of language
  bindings and adds no rules of its own.
- Two operations that put text in: `Op::Add { path, content }` creates a document (never over an
  existing one; a name that would take over another document's name links rewrites those links to
  a path), and `Op::Replace { path, content }` replaces the whole text of one (its old text is the
  declared removal; links from other documents keep working, and a replacement that drops a
  heading another document links to is refused). A text that does not end with a line break gets
  one. On the command line: `textree add <folder> <path> <file>` and
  `textree replace <folder> <path> <file>` (`-` reads standard input).
- Scope and planned contracts (design stage).
- `textree` crate: reads Markdown documents (links, wiki links, tags, headings, with byte ranges; code is
  never read) and derives a relation graph — resolved links, backlinks, tags, broken links and orphans.
  A wiki link with a bare name that several documents carry goes to the nearest one: the same folder, then
  the deeper shared ancestor folder, then the shorter path, then alphabetical order. Output is
  deterministic.
- `textree-folder` crate: a read port over a folder on disk.
- A command line tool (not published) to look at the result: `textree graph <folder> [--json]` and
  `textree check <folder>`, which lists broken links as `path:line` and exits with 1 when there are any.
- A small corpus with a golden relation graph under `tests/data/corpus`.
- Change sets: moving, renaming and deleting a document, an asset or a folder is planned as a
  checked change set (moves, rewritten documents, deletions, folders left empty). Every link that
  resolved still resolves to the same document; only links whose meaning would change are
  rewritten, and nothing else in a document changes by a byte. A folder that is renamed takes its
  folder document (`name/name.md`) along; relative links that leave the root keep pointing at the
  same place; links that were already broken are left as they were.
- A change is refused when its destination has a hidden (dot-prefixed) piece, since hidden names
  are never read, or goes through a symbolic link, which could lead out of the folder. A change
  that the folder does not match once it is written is undone.
- A write port (`WritePort`) and a folder implementation: a change set is committed whole or not
  at all, refused when what it was planned against has changed, and undone when a step fails.
- Read results keep the byte span of every link destination, wiki link name and reference
  definition; `graph --json` lists the definitions of each document (`definitions`).
- Command line: `textree move`, `textree delete` (plans by default, `--apply` writes,
  `--plan <file>` saves) and `textree apply`.
- Splitting and merging: `textree split <folder> <doc> [--level N]` turns a document into a folder
  document plus one new document per section (`--level` defaults to 2), and
  `textree merge <folder> <into> <from>...` appends documents to another one as sections, with their
  headings one level deeper. Both are planned like any change set (`--apply`, `--plan`, the budget
  options) and committed whole or not at all. Links keep their meaning: a link to a section follows
  the section, a link to a document that was merged goes to the section it became, a name that
  would now mean another document is written as a path, and links that were broken stay as they
  were. Same-document anchors that now cross documents become links. Nothing but links and the
  declared structure (the list of sections, a section title, a heading's level) changes; refused
  when text would be lost or changed (front matter of a merged document, a footnote that crosses
  sections, reference definitions that disagree, a heading that would pass level 6, a name that is
  already taken).
- Heading anchors follow the rule of the common slug algorithm (github-slugger 2.x: lower case, keep
  letters, marks, numbers, `_`, `-` and spaces, spaces become `-`, repeated anchors get `-1`, `-2`).
  A link fragment names a heading by its anchor or by its text; a heading that reads the same as
  another is named by its anchor.
- The reader exposes headings with their level, footnotes and links to a heading of the same
  document.

### Changed

- Planning outcomes and look-ups as JSON work on any read port, not only on a folder. In Rust, `Failure`, `FailureKind`
  and `applied_line` moved from `textree_folder::edit` to `textree::request`, and `textree_folder::look::{answer, OPS}` to
  `textree::look`.
- The reading tools of the MCP server answer within `max_tokens` and send their result once, as text without
  structured content. `read_document` gives pages of text (a section with `section` or `line`) instead of the
  whole text with every position; `tree` folds what does not fit; `check` gives `{broken, total, next?}`. The links of a
  document, which `read_document` gave, are in `related`. The `graph` tool is gone: the whole
  graph of a folder does not fit an agent. The command line, the C interface and the .NET binding still have it.
- The `tree` operation of the C interface takes `depth`, `skip` and `max_tokens`; folders that are not
  opened carry `folded`, the number of documents under them.
- A new name that some file system cannot hold is refused when the plan is made, on every platform:
  the characters `< > " | ? *` and control characters, a name that ends in a dot or a space, and the
  Windows device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`-`COM9`, `LPT1`-`LPT9`). Such a move used to
  plan fine and then fail while being applied on Windows (everything was put back). Names that already
  exist in the folder are not affected.
- A folder no longer reaches outside itself through a symbolic link: a link to a file outside the
  folder is skipped like a link to a folder (it is not listed, read or changed, and links to it are
  broken). A link to a file inside the folder is still read like the file.
- A tag has to start with a letter or an underscore. Written forms that start with a digit
  (`#123`, `#1577th`, `#2024-goals`) are no longer read as tags; front matter tags are not
  affected.
- A wiki link that starts with a slash (`[[/name]]`) names a path from the root, so a document in
  the root can be told apart from a nearer document with the same name.
- A collapsed reference link (`[text][]`) now covers its trailing brackets in its text and range.
- A saved plan has format version 2: it carries the operations it was made from (`ops`, e.g.
  `{"op": "move", "from": …, "to": …}`) and the permission it relies on (`policy`:
  `{"break_links": …}`, true only when the plan does leave a link broken). Limits
  (`--max-touched`, `--max-bytes`) decide whether a plan is made and are not recorded. `textree apply`
  first refuses a stale plan, then plans the operations again on the folder as it is and writes
  only when that gives exactly the saved plan, as JSON (a field added, left out or changed counts)
  — an edited plan is refused with `refused [plan]: …` and nothing is written. Version 1 plans, which carry no operations, are
  refused; make them again.
- A change set may list `new_broken` (links in new text that do not resolve) and `orphaned`
  (documents left with no links to them); both are reported, not refused, and absent when empty.
- Names, paths, heading fragments and tags compare in Unicode normalization form C. A link written in
  one form now finds a document whose file name is stored in the other (for example a decomposed
  Korean or accented name on disk and a precomposed one typed in a link); tags in both forms are one
  tag, shown in form C. A rewritten link keeps the form its writer used, and paths in the graph keep
  the stored spelling. Names that differ only in normalization form clash.
- A path given to an operation or a read (`move a.md …`, `read_document`) names the stored node
  whichever normalization form it is typed in, and a plan records the stored spelling. A new name
  is written as typed, inside an existing folder's stored spelling.
- A change set has a `creates` list (new documents, never replacing a file) and a write can carry a
  `note` that the plan shows; both are optional in a saved plan.

### Fixed

- `Textree.Ingest` asks the model the same question on every platform. On Windows the lines of a prompt ended
  with a carriage return and a line feed.
- Text results of the MCP server carry letters and marks as written. Every letter outside ASCII, and marks
  such as a backtick, `<`, `&` and `'`, went out as a six-character escape (`\uXXXX`), so a document in a
  non-Latin script came back two to three times its length. Characters
  outside the basic plane, such as emoji, are still escaped.
