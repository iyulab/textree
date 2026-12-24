using System.IO.Pipelines;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.Extensions.AI;
using Microsoft.Extensions.DependencyInjection;
using ModelContextProtocol;
using ModelContextProtocol.Client;
using ModelContextProtocol.Protocol;
using ModelContextProtocol.Server;
using Textree.Ingest;
using Xunit;

namespace Textree.Mcp.Tests;

/// <summary>The tools on a server of one's own, over documents that are not in a folder.</summary>
public sealed class HostTests
{
    private static CancellationToken Ct => TestContext.Current.CancellationToken;

    /// <summary>A server in this process with two hierarchies; which one a call works on is in the ticket it carries.</summary>
    private sealed class Server : IAsyncDisposable
    {
        private readonly CancellationTokenSource _stop = new();
        private readonly List<Task> _running = [];
        private readonly ServiceProvider _services;

        public Server(Action<TextreeToolsOptions>? more = null, Action<IMcpServerBuilder>? alongside = null)
        {
            var services = new ServiceCollection();
            var builder = services.AddMcpServer().WithTextreeTools(o =>
            {
                o.Arguments.Add(new ToolArgument("ticket", new JsonObject { ["type"] = "string", ["description"] = "The ticket you were given." }));
                o.Open = async (request, ct) =>
                {
                    var ticket = request.Params!.Arguments!["ticket"].GetString();
                    return ticket switch
                    {
                        "secret-red" => await StoredTree.ReadAsync(Red, ct),
                        "secret-blue" => await StoredTree.ReadAsync(Blue, ct),
                        "broken" => throw new InvalidOperationException("connection string"),
                        _ => throw new McpException("This ticket opens nothing."),
                    };
                };
                more?.Invoke(o);
            });
            alongside?.Invoke(builder);
            _services = services.BuildServiceProvider();
        }

        public MemoryKnowledgeStore Red { get; } = new MemoryKnowledgeStore("red").Write("index.md", "# Red\n\n[[rose]]\n").Write("rose.md", "# Rose\n");
        public MemoryKnowledgeStore Blue { get; } = new MemoryKnowledgeStore("blue").Write("index.md", "# Blue\n\n[[sky]]\n").Write("sky.md", "# Sky\n");

        public async Task<McpClient> Connect()
        {
            Pipe up = new(), down = new();
            var options = _services.GetRequiredService<Microsoft.Extensions.Options.IOptions<McpServerOptions>>().Value;
            var server = McpServer.Create(new StreamServerTransport(up.Reader.AsStream(), down.Writer.AsStream()), options, serviceProvider: _services);
            _running.Add(server.RunAsync(_stop.Token));
            return await McpClient.CreateAsync(new StreamClientTransport(up.Writer.AsStream(), down.Reader.AsStream()), cancellationToken: Ct);
        }

        public async ValueTask DisposeAsync()
        {
            await _stop.CancelAsync();
            await Task.WhenAll(_running).ConfigureAwait(ConfigureAwaitOptions.SuppressThrowing);
            await _services.DisposeAsync();
            _stop.Dispose();
        }
    }

    private static Task<CallToolResult> Call(McpClient client, string tool, object args) => client.CallToolAsync(
        tool, JsonSerializer.SerializeToElement(args).EnumerateObject().ToDictionary(p => p.Name, p => (object?)p.Value), cancellationToken: Ct).AsTask();

    private static string All(CallToolResult r) => string.Join("\n", r.Content.OfType<TextContentBlock>().Select(t => t.Text));

    private static string PlanId(CallToolResult r) => r.StructuredContent!.Value.GetProperty("plan_id").GetString()!;

    private static async Task<string?> Content(MemoryKnowledgeStore store, string path) =>
        (await store.ReadAsync([path], Ct)).Select(d => Encoding.UTF8.GetString(d.Content.Span)).SingleOrDefault();

    [Fact]
    public async Task Each_call_on_one_connection_works_on_the_documents_its_ticket_opens()
    {
        await using var server = new Server();
        await using var client = await server.Connect();
        Assert.Contains("rose.md", All(await Call(client, "tree", new { ticket = "secret-red" })));
        var blue = All(await Call(client, "tree", new { ticket = "secret-blue" }));
        Assert.Contains("sky.md", blue);
        Assert.DoesNotContain("rose.md", blue);

        var plan = await Call(client, "move", new { ticket = "secret-red", from = "rose.md", to = "flowers/tulip.md" });
        Assert.NotEqual(true, plan.IsError);
        // The id of a plan means nothing to other documents.
        var elsewhere = await Call(client, "apply_plan", new { ticket = "secret-blue", plan_id = PlanId(plan) });
        Assert.True(elsewhere.IsError);
        Assert.Contains("no plan", All(elsewhere));
        // Nor does the plan itself.
        Assert.True((await Call(client, "apply_plan", new { ticket = "secret-blue", plan = plan.StructuredContent })).IsError);

        var applied = await Call(client, "apply_plan", new { ticket = "secret-red", plan_id = PlanId(plan) });
        Assert.NotEqual(true, applied.IsError);
        Assert.Equal("# Red\n\n[[tulip]]\n", await Content(server.Red, "index.md"));
        Assert.Equal("# Blue\n\n[[sky]]\n", await Content(server.Blue, "index.md"));
        Assert.DoesNotContain("secret", All(plan) + plan.StructuredContent + All(applied));
    }

    [Fact]
    public async Task An_agent_cannot_change_what_the_host_keeps()
    {
        IReadOnlyList<string> keep = [];
        var store = new MemoryKnowledgeStore("kept").Write("index.md", "# Index\n\n[[rose]]\n").Write("rose.md", "# Rose\n");
        await using var server = new Server(o => o.Open = async (_, ct) =>
        {
            var tree = await StoredTree.ReadAsync(store, ct);
            tree.Keep = keep;
            return tree;
        });
        await using var client = await server.Connect();
        Assert.All(await client.ListToolsAsync(cancellationToken: Ct), t => Assert.DoesNotContain("\"keep\"", t.JsonSchema.GetRawText()));

        var plan = await Call(client, "move", new { ticket = "any", from = "rose.md", to = "tulip.md" });
        Assert.NotEqual(true, plan.IsError);
        // Someone settles the document after the plan was made.
        keep = ["rose.md"];
        foreach (var late in new[]
        {
            await Call(client, "apply_plan", new { ticket = "any", plan_id = PlanId(plan) }),
            await Call(client, "apply_plan", new { ticket = "any", plan = plan.StructuredContent }),
            await Call(client, "move", new { ticket = "any", from = "rose.md", to = "tulip.md" }),
            await Call(client, "plan_changes", new { ticket = "any", operations = new[] { new { op = "append", path = "rose.md", content = "Red." } } }),
        })
        {
            Assert.True(late.IsError);
            Assert.Contains("refused [keep] rose.md", All(late));
        }
        Assert.Equal("# Rose\n", await Content(store, "rose.md"));
        // The link in what is kept follows what moves elsewhere.
        keep = ["index.md"];
        Assert.NotEqual(true, (await Call(client, "apply_plan", new { ticket = "any", plan_id = PlanId(plan) })).IsError);
        Assert.Equal("# Index\n\n[[tulip]]\n", await Content(store, "index.md"));
    }

    [Fact]
    public async Task Calls_at_the_same_time_do_not_mix()
    {
        await using var server = new Server();
        await using var first = await server.Connect();
        await using var second = await server.Connect();
        await Task.WhenAll(Enumerable.Range(0, 200).Select(async i =>
        {
            var (ticket, own, other) = i % 2 == 0 ? ("secret-red", "rose.md", "sky.md") : ("secret-blue", "sky.md", "rose.md");
            var text = All(await Call(i % 3 == 0 ? first : second, "tree", new { ticket }));
            Assert.Contains(own, text);
            Assert.DoesNotContain(other, text);
        }));
    }

    [Fact]
    public async Task Two_plans_for_the_same_documents_at_once_leave_one_applied()
    {
        await using var server = new Server();
        await using var client = await server.Connect();
        var plans = await Task.WhenAll(Enumerable.Range(0, 6).Select(i =>
            Call(client, "add_document", new { ticket = "secret-red", path = $"new{i}.md", content = "# New\n" })));
        var results = await Task.WhenAll(plans.Select(p => Call(client, "apply_plan", new { ticket = "secret-red", plan_id = PlanId(p) })));
        Assert.Single(results, r => r.IsError != true);
        Assert.All(results.Where(r => r.IsError == true), r => Assert.Contains("stale: ", All(r)));
        Assert.Equal(3, (await server.Red.ListAsync(Ct)).Count);
    }

    [Fact]
    public async Task A_call_without_a_good_ticket_is_turned_down()
    {
        await using var server = new Server();
        await using var client = await server.Connect();
        var missing = await Call(client, "tree", new { });
        Assert.True(missing.IsError);
        Assert.Equal("error: missing argument: ticket\n", All(missing));
        var wrong = await Call(client, "tree", new { ticket = "guess" });
        Assert.True(wrong.IsError);
        Assert.Contains("This ticket opens nothing.", All(wrong));
        // What went wrong inside the host stays there.
        var broken = await Call(client, "tree", new { ticket = "broken" });
        Assert.True(broken.IsError);
        Assert.DoesNotContain("connection string", All(broken));
    }

    [Fact]
    public async Task An_added_argument_is_in_the_schema_of_every_textree_tool_and_of_no_other()
    {
        await using var server = new Server(alongside: b => b.WithTools([McpServerTool.Create((int a) => a + 1, new() { Name = "host_tool" })]));
        await using var client = await server.Connect();
        var tools = await client.ListToolsAsync(cancellationToken: Ct);
        Assert.Equal(17, tools.Count);
        foreach (var tool in tools)
        {
            var has = tool.JsonSchema.GetProperty("properties").TryGetProperty("ticket", out _);
            var required = tool.JsonSchema.TryGetProperty("required", out var r) && r.EnumerateArray().Any(n => n.GetString() == "ticket");
            Assert.Equal((tool.Name != "host_tool", tool.Name != "host_tool"), (has, required));
        }
        // The host's own tools are called as they were, also with an argument they do not know.
        Assert.Equal("2", All(await Call(client, "host_tool", new { a = 1, more = true })));
    }

    [Fact]
    public void What_cannot_work_is_said_when_the_tools_are_added()
    {
        var builder = new ServiceCollection().AddMcpServer();
        Assert.Contains("Open", Assert.Throws<ArgumentException>(() => builder.WithTextreeTools(_ => { })).Message);
        var taken = Assert.Throws<ArgumentException>(() => builder.WithTextreeTools(o =>
        {
            o.Open = (_, _) => new(new Folder("."));
            o.Arguments.Add(new ToolArgument("query", []));
        }));
        Assert.Contains("query", taken.Message);
    }

    [Fact]
    public async Task Ingest_is_there_with_an_ingester_and_plans_on_the_documents_of_the_call()
    {
        await using var server = new Server(o => o.Ingester = tree => new Ingester(tree, new NoModel()));
        await using var client = await server.Connect();
        server.Red.Write("known.md", "# Known\n\nA paragraph that is only in red.\n");
        // Text that is there already is recognized without asking the model; where it is not, the model is asked.
        Assert.Contains("\"empty\"", All(await Call(client, "ingest", new { ticket = "secret-red", text = "A paragraph that is only in red." })));
        Assert.DoesNotContain("\"empty\"", All(await Call(client, "ingest", new { ticket = "secret-blue", text = "A paragraph that is only in red." })));
    }

    [Fact]
    public async Task The_store_of_plans_can_be_shared_between_servers()
    {
        var shared = new MemoryPlanStore();
        await using var one = new Server(o => o.Plans = shared);
        await using var two = new Server(o => o.Plans = shared);
        await using var first = await one.Connect();
        await using var second = await two.Connect();
        var plan = await Call(first, "add_document", new { ticket = "secret-red", path = "new.md", content = "# New\n" });
        Assert.NotEqual(true, (await Call(second, "apply_plan", new { ticket = "secret-red", plan_id = PlanId(plan) })).IsError);
        Assert.Equal("# New\n", await Content(two.Red, "new.md"));
    }

    [Fact]
    public async Task Many_plans_for_one_hierarchy_do_not_push_out_those_of_another()
    {
        var plans = new MemoryPlanStore();
        await plans.KeepAsync("quiet", "a", "1", Ct);
        for (var i = 0; i < 500; i++)
        {
            await plans.KeepAsync("busy", $"{i}", "2", Ct);
        }
        Assert.Equal("1", await plans.FindAsync("quiet", "a", Ct));
        Assert.Null(await plans.FindAsync("busy", "0", Ct));
        Assert.Equal("2", await plans.FindAsync("busy", "499", Ct));
    }

    private sealed class NoModel : IChatClient
    {
        public Task<ChatResponse> GetResponseAsync(IEnumerable<ChatMessage> messages, ChatOptions? options = null, CancellationToken cancellationToken = default) =>
            throw new InvalidOperationException("no model");

        public IAsyncEnumerable<ChatResponseUpdate> GetStreamingResponseAsync(IEnumerable<ChatMessage> messages, ChatOptions? options = null, CancellationToken cancellationToken = default) =>
            throw new InvalidOperationException("no model");

        public object? GetService(Type serviceType, object? serviceKey = null) => null;

        public void Dispose()
        {
        }
    }
}
