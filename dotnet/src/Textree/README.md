# Textree

Textree for .NET: a deterministic engine over a folder of Markdown documents. It reads the hierarchy, links,
wiki links, backlinks and tags, and changes the folder without breaking them: a change is first a plan, the plan
is checked, and it is written whole or not at all. No language model and no network.

```sh
dotnet add package Textree --prerelease
```

<!-- snippet: compile packages="Textree" -->
```csharp
using System.Text.Json.Nodes;
using Textree;

var notes = new Folder("path/to/notes");

// Reading: every call sees the folder as it is now.
Console.WriteLine(notes.Graph().Value);

// Changing: plan first. Nothing is written until the plan is applied.
var plan = notes.Plan(new JsonObject { ["op"] = "move", ["from"] = "a.md", ["to"] = "archive/a.md" });
if (!plan.Ok)
{
    Console.WriteLine(plan.Error!.Message); // why it was refused, for example a link it would break
    return;
}

// Applying is refused (kind "stale") if the folder changed after the plan was made.
var applied = notes.Apply(plan.Value!);
Console.WriteLine(applied.Ok ? "moved, with the links to it rewritten" : applied.Error!.Message);
```

Results are JSON (`System.Text.Json.Nodes`).

`notes.Keep = ["policy.md", "signed"]` names documents and folders to leave as they are: a change to them is refused when
it is planned and when it is applied, while links in them still follow what moves elsewhere.

## Documents in a store of your own

Documents do not have to be files. Implement `IKnowledgeStore` over your database (list, read, commit) and read it
into a `StoredTree`, which answers and plans as `Folder` does. Applying a plan hands your store one `StoreChanges` to
commit in one transaction, or to turn down when something changed.

Links to these documents that are kept elsewhere are yours to change: `Follow(plan, links)` says where each has to point
once the plan is written, also when a document is split or merged.

<!-- snippet: compile packages="Textree" -->
```csharp
using System.Text.Json.Nodes;
using Textree;

IKnowledgeStore store = new MemoryKnowledgeStore("notes").Write("a.md", "# A\n"); // yours goes here

var tree = await StoredTree.ReadAsync(store);
var plan = tree.Plan(new JsonObject { ["op"] = "move", ["from"] = "a.md", ["to"] = "archive/a.md" });
var applied = await tree.ApplyAsync(plan.Value!);
Console.WriteLine(applied.Ok ? "moved" : applied.Error!.Message);
```

`KnowledgeStoreCheck.RunAsync` tests your implementation against the contract; run it in your test suite.

The package carries the native library for Windows, macOS and Linux (glibc 2.28 or later, and musl), each on x64
and arm64. It needs .NET 10.

Documentation and source: <https://github.com/iyulab/textree>. License: MIT.
