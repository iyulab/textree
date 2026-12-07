# Textree

Textree for .NET: a deterministic engine over a folder of Markdown documents. It reads the hierarchy, links,
wiki links, backlinks and tags, and changes the folder without breaking them: a change is first a plan, the plan
is checked, and it is written whole or not at all. No language model and no network.

```sh
dotnet add package Textree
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

The package carries the native library for Windows, macOS and Linux (glibc 2.28 or later, and musl), each on x64
and arm64. It needs .NET 10.

Documentation and source: <https://github.com/iyulab/textree>. License: MIT.
