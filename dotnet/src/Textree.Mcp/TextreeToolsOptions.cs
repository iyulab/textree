using System.Text.Json.Nodes;
using ModelContextProtocol.Protocol;
using ModelContextProtocol.Server;
using Textree.Ingest;

namespace Textree.Mcp;

/// <summary>What the Textree tools of a server work on.</summary>
public sealed class TextreeToolsOptions
{
    /// <summary>
    /// Gives the documents a call works on. It is asked for every call of a tool and nothing is remembered between calls,
    /// so one connection can work on several hierarchies. It sees the whole request: the arguments, the ones you added
    /// with <see cref="Arguments"/> included, the user, and the services of the request. Required; there is no default.
    /// </summary>
    /// <remarks>
    /// For a store: <c>async (request, ct) => await StoredTree.ReadAsync(StoreFor(request), ct)</c>. To turn a call down,
    /// throw a <see cref="ModelContextProtocol.McpException"/>: the caller is told its message. The message of any other
    /// exception is not passed on. What agents are to leave as it is, and how much one change may touch, go in
    /// <see cref="DocumentTree.Keep"/>, <see cref="DocumentTree.MaxTouched"/> and <see cref="DocumentTree.MaxBytes"/> of the
    /// documents you give; no tool has an argument for them.
    /// </remarks>
    public Func<RequestContext<CallToolRequestParams>, CancellationToken, ValueTask<DocumentTree>>? Open { get; set; }

    /// <summary>
    /// Makes the ingester of a call from the documents <see cref="Open"/> gave. The <c>ingest</c> tool, which uses its
    /// language model, is there only when this is set.
    /// </summary>
    public Func<DocumentTree, Ingester>? Ingester { get; set; }

    /// <summary>
    /// Arguments of your own that every tool takes besides its own — a ticket you check in <see cref="Open"/>, say. Only
    /// <see cref="Open"/> uses them; they are in no plan and no answer.
    /// </summary>
    public IList<ToolArgument> Arguments { get; } = [];

    /// <summary>Where plans are kept to be applied by their id. In memory by default.</summary>
    public IPlanStore Plans { get; set; } = new MemoryPlanStore();
}

/// <summary>An argument a host adds to every tool.</summary>
/// <param name="Name">Its name; no tool has one of that name already.</param>
/// <param name="Schema">Its JSON Schema, with a description for the agent: <c>{"type": "string", "description": "…"}</c>.</param>
/// <param name="Required">Whether a call without it is turned down.</param>
public sealed record ToolArgument(string Name, JsonObject Schema, bool Required = true);
