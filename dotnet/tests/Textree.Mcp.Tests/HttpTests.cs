using System.Security.Claims;
using System.Text.Json;
using Microsoft.AspNetCore.Builder;
using Microsoft.AspNetCore.Hosting;
using Microsoft.AspNetCore.Http;
using Microsoft.Extensions.DependencyInjection;
using Microsoft.Extensions.Logging;
using ModelContextProtocol;
using ModelContextProtocol.Client;
using ModelContextProtocol.Protocol;
using Xunit;

namespace Textree.Mcp.Tests;

/// <summary>The tools on a server over HTTP, where the documents follow from the request and not from an argument.</summary>
public sealed class HttpTests
{
    private static CancellationToken Ct => TestContext.Current.CancellationToken;

    /// <summary>What the next call of this flow sends in its header.</summary>
    private static readonly AsyncLocal<string?> Ticket = new();

    private sealed class SendsTicket() : DelegatingHandler(new HttpClientHandler())
    {
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken)
        {
            if (Ticket.Value is { } ticket)
            {
                request.Headers.Add("X-Ticket", ticket);
            }
            return base.SendAsync(request, cancellationToken);
        }
    }

    /// <summary>A service of the host that lives as long as one request.</summary>
    private sealed class Desk(IHttpContextAccessor http)
    {
        public string? Ticket => http.HttpContext?.Request.Headers["X-Ticket"];
    }

    private sealed class Server : IAsyncDisposable
    {
        private readonly WebApplication _app;

        private Server(WebApplication app) => _app = app;

        public Dictionary<string, MemoryKnowledgeStore> Stores { get; } = new[] { "red", "blue" }.ToDictionary(
            name => name, name => new MemoryKnowledgeStore(name).Write($"{name}.md", $"# {name}\n"));

        /// <param name="stateless">Whether the server keeps no sessions.</param>
        /// <param name="byUser">Whether the documents follow from who is signed in, rather than from the header.</param>
        public static async Task<Server> Start(bool stateless, bool byUser = false)
        {
            var builder = WebApplication.CreateSlimBuilder();
            builder.Logging.ClearProviders();
            builder.WebHost.UseUrls("http://127.0.0.1:0");
            builder.Services.AddHttpContextAccessor().AddScoped<Desk>();
            Server? server = null;
            builder.Services.AddMcpServer().WithHttpTransport(o => o.Stateless = stateless).WithTextreeTools(o => o.Open = async (request, ct) =>
            {
                var name = byUser ? request.User?.Identity?.Name : request.Services!.GetRequiredService<Desk>().Ticket;
                return server!.Stores.TryGetValue(name ?? "", out var store)
                    ? await StoredTree.ReadAsync(store, ct)
                    : throw new McpException("This ticket opens nothing.");
            });
            var app = builder.Build();
            if (byUser)
            {
                // Stands for the sign-in of the host.
                app.Use((context, next) =>
                {
                    var name = context.Request.Headers["X-Ticket"].ToString();
                    context.User = new ClaimsPrincipal(new ClaimsIdentity([new(ClaimTypes.NameIdentifier, name), new(ClaimTypes.Name, name)], "test"));
                    return next();
                });
            }
            app.MapMcp();
            server = new Server(app);
            await app.StartAsync(Ct);
            return server;
        }

        public Task<McpClient> Connect() => McpClient.CreateAsync(
            new HttpClientTransport(
                new HttpClientTransportOptions { Endpoint = new Uri(_app.Urls.Single()), TransportMode = HttpTransportMode.StreamableHttp },
                new HttpClient(new SendsTicket()), ownsHttpClient: true),
            cancellationToken: Ct);

        public ValueTask DisposeAsync() => _app.DisposeAsync();
    }

    private static async Task<CallToolResult> Call(McpClient client, string? ticket, string tool, object args)
    {
        Ticket.Value = ticket;
        return await client.CallToolAsync(
            tool, JsonSerializer.SerializeToElement(args).EnumerateObject().ToDictionary(p => p.Name, p => (object?)p.Value), cancellationToken: Ct);
    }

    private static string All(CallToolResult r) => string.Join("\n", r.Content.OfType<TextContentBlock>().Select(t => t.Text));

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task Each_call_on_one_connection_works_on_the_documents_its_header_opens(bool stateless)
    {
        await using var server = await Server.Start(stateless);
        await using var client = await server.Connect();
        await Task.WhenAll(Enumerable.Range(0, 100).Select(async i =>
        {
            var (own, other) = i % 2 == 0 ? ("red", "blue") : ("blue", "red");
            var text = All(await Call(client, own, "tree", new { }));
            Assert.Contains($"{own}.md", text);
            Assert.DoesNotContain($"{other}.md", text);
        }));

        var plan = await Call(client, "red", "move", new { from = "red.md", to = "moved.md" });
        var id = plan.StructuredContent!.Value.GetProperty("plan_id").GetString()!;
        Assert.Contains("no plan", All(await Call(client, "blue", "apply_plan", new { plan_id = id })));
        Assert.NotEqual(true, (await Call(client, "red", "apply_plan", new { plan_id = id })).IsError);
        Assert.Equal("moved.md", Assert.Single(await server.Stores["red"].ListAsync(Ct)).Path);
        Assert.Equal("blue.md", Assert.Single(await server.Stores["blue"].ListAsync(Ct)).Path);

        foreach (var bad in new[] { null, "green" })
        {
            var refused = await Call(client, bad, "tree", new { });
            Assert.True(refused.IsError);
            Assert.Contains("This ticket opens nothing.", All(refused));
        }
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task The_documents_can_follow_from_who_is_signed_in(bool stateless)
    {
        await using var server = await Server.Start(stateless, byUser: true);
        foreach (var name in new[] { "red", "blue" })
        {
            Ticket.Value = name;
            await using var client = await server.Connect();
            Assert.Contains($"{name}.md", All(await Call(client, name, "tree", new { })));
        }
    }
}
