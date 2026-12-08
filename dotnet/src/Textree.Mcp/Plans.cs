using System.Security.Cryptography;
using System.Text;
using System.Text.Json.Nodes;
using ModelContextProtocol.Protocol;

namespace Textree.Mcp;

/// <summary>The plans kept for the documents of one call.</summary>
internal sealed class Plans(IPlanStore store, string key)
{
    /// <summary>Keeps a plan and says under which id.</summary>
    public async Task<TextContentBlock> Keep(JsonNode plan, CancellationToken cancellationToken)
    {
        var json = plan.ToJsonString();
        var id = Convert.ToHexStringLower(SHA256.HashData(Encoding.UTF8.GetBytes(json)), 0, 6);
        await store.KeepAsync(key, id, json, cancellationToken);
        return new TextContentBlock { Text = $"plan_id: {id}" };
    }

    public async Task<JsonNode?> Find(string id, CancellationToken cancellationToken) =>
        await store.FindAsync(key, id.Trim(), cancellationToken) is { } plan ? JsonNode.Parse(plan) : null;
}
