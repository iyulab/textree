// Run by run.sh against the packed packages: the native library loads, reads a folder and changes it.
using System.Runtime.InteropServices;
using System.Text.Json.Nodes;
using Microsoft.Extensions.AI;
using Microsoft.Extensions.DependencyInjection;
using ModelContextProtocol.Server;
using Textree;
using Textree.Ingest;
using Textree.Mcp;

var root = Directory.CreateTempSubdirectory("textree-consumer-").FullName;
try
{
    File.WriteAllText(Path.Combine(root, "a.md"), "# A\n\nSee [[카페]].\n");
    File.WriteAllText(Path.Combine(root, "카페.md"), "# 카페\n\nText already here.\n");
    var notes = new Folder(root);

    var plan = notes.Plan(new JsonObject { ["op"] = "move", ["from"] = "카페.md", ["to"] = "places/커피.md" });
    Check(plan.Ok, plan.Error?.Message);
    Check(File.Exists(Path.Combine(root, "카페.md")), "a plan wrote to the folder");
    var applied = notes.Apply(plan.Value!);
    Check(applied.Ok, applied.Error?.Message);
    Check(File.Exists(Path.Combine(root, "places", "커피.md")), "the document did not move");
    Check(File.ReadAllText(Path.Combine(root, "a.md")).Contains("커피"), "the link was not rewritten");
    Check(notes.Apply(plan.Value!) is { Ok: false, Error.Kind: "stale" }, "an old plan was not refused");

    // Text the folder already holds is recognized without asking the model.
    var known = await new Ingester(notes, new NoModel()).IngestAsync(new IngestRequest("Text already here."));
    Check(known.Outcome == "empty", $"ingest: {known.Outcome} {string.Join(' ', known.Violations ?? [])}");

    // Documents from a store go through the same library, and the tools can be added to a server.
    var store = new MemoryKnowledgeStore("consumer").Write("a.md", "# A\n\n[[b]]\n").Write("b.md", "# B\n");
    var tree = await StoredTree.ReadAsync(store);
    var stored = await tree.ApplyAsync(tree.Plan(new JsonObject { ["op"] = "move", ["from"] = "b.md", ["to"] = "c.md" }).Value!);
    Check(stored.Ok, stored.Error?.Message);
    var services = new ServiceCollection();
    services.AddMcpServer().WithTextreeTools(tools => tools.Open = async (_, ct) => await StoredTree.ReadAsync(store, ct));
    Check(services.Any(s => s.ServiceType == typeof(McpServerTool)), "no tools were added");

    Console.WriteLine($"ok {RuntimeInformation.RuntimeIdentifier} {typeof(Folder).Assembly.GetName().Version?.ToString(3)}");
    return 0;
}
finally
{
    Directory.Delete(root, recursive: true);
}

static void Check(bool holds, string? otherwise)
{
    if (!holds)
    {
        throw new InvalidOperationException(otherwise);
    }
}

sealed class NoModel : IChatClient
{
    public Task<ChatResponse> GetResponseAsync(IEnumerable<ChatMessage> messages, ChatOptions? options = null, CancellationToken cancellationToken = default) =>
        throw new InvalidOperationException("the model was asked");

    public IAsyncEnumerable<ChatResponseUpdate> GetStreamingResponseAsync(IEnumerable<ChatMessage> messages, ChatOptions? options = null, CancellationToken cancellationToken = default) =>
        throw new InvalidOperationException("the model was asked");

    public object? GetService(Type serviceType, object? serviceKey = null) => null;

    public void Dispose()
    {
    }
}
