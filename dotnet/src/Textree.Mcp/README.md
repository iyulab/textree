# Textree.Mcp

The [Textree](https://www.nuget.org/packages/Textree) tools for an MCP server of your own. An agent finds and reads
Markdown documents, and changes them through plans that keep the links between them working.

```sh
dotnet add package Textree.Mcp --prerelease
```

<!-- snippet: compile packages="Textree.Mcp" -->
```csharp
using Microsoft.Extensions.DependencyInjection;
using Textree;
using Textree.Mcp;

IKnowledgeStore store = new MemoryKnowledgeStore("notes"); // yours goes here

var services = new ServiceCollection();
services.AddMcpServer(server => server.ServerInstructions = TextreeTools.Instructions)
    .WithTextreeTools(tools => tools.Open = async (request, ct) => await StoredTree.ReadAsync(store, ct));
```

- **`Open` is asked for every call** and sees the whole request, so one server — and one connection — can serve many
  hierarchies without mixing them. Which one a call may work on is your decision; throw an `McpException` to turn it down.
  `new Folder(path)` gives a folder on disk.
- **`Keep`**, on the documents `Open` gives, names documents and folders that agents are to leave as they are:
  `new Folder(path) { Keep = ["policy.md", "signed"] }`. A plan that would change one is refused, also when it is applied.
  No tool has an argument for it, so an agent cannot take it off.
- **Over HTTP**, `request.User` is who is signed in and `request.Services` are the services of that HTTP request, so a
  header is read through `IHttpContextAccessor`. This holds for every call as long as the transport's
  `PerSessionExecutionContext` stays off, its default.
- **`Arguments`** adds arguments of your own to every tool, for `Open` to read: a ticket you check, say.
- **Plans** are kept under the key of their documents, in memory. Give an `IPlanStore` when several servers answer the
  same agent.
- **`Ingester`** adds the `ingest` tool, which uses the language model you give it.

Transport, authentication and permissions are your server's.

Documentation and source: <https://github.com/iyulab/textree>. License: MIT.
