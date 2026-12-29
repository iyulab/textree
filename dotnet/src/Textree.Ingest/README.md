# Textree.Ingest

Places new text in a folder of Markdown documents. It walks the folders from the top with a language model you
supply (`IChatClient`), picks a place for each piece of the text, and returns a plan that the
[Textree](https://www.nuget.org/packages/Textree) engine has checked. It writes nothing itself: you decide
whether to apply the plan.

```sh
dotnet add package Textree.Ingest --prerelease
```

```csharp
using Microsoft.Extensions.AI;
using Textree;
using Textree.Ingest;

IChatClient chat = /* any chat client */;
var notes = new Folder("path/to/notes");

var result = await new Ingester(notes, chat).IngestAsync(new IngestRequest("The text to file."));
if (result.Outcome == "planned")
{
    notes.Apply(result.Plan!);
}
```

`Outcome` is `planned`, `empty` (the folder already holds the text) or `failed` (`Violations` says why).

The text goes in as it is. With `new IngestOptions { Rewrite = true }` a hasty note, a chat or minutes go in piece by
piece: each line where it belongs, in the text's own words, with the name of what it is about in front when the piece does not say it.
Only a text in another language than the documents is worded anew. No line that is there changes. Show the user what the result then also says: `Dropped` (left out, with
why), `Verbatim` (put in word for word), `StandsBeside` (an old line that a new one says otherwise) and `Compared` (words of the text
that are nowhere in what is written, and the other way round — words, not meaning).

The text, and the names and parts of the documents it is compared with, go to the model you supply. Textree does
not judge whether text is sensitive.

Documentation and source: <https://github.com/iyulab/textree>. License: MIT.
