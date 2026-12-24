using System.Security.Cryptography;
using System.Text;
using System.Text.Json.Nodes;

namespace Textree.Mcp;

/// <summary>The plans kept for the documents of one call.</summary>
internal sealed class Plans(IPlanStore store, string key)
{
    private const string Id = "plan_id";

    /// <summary>
    /// Keeps a plan and writes the id it is kept under into it, first. The id is in the plan and not beside it because
    /// a client may show its model only the structured content of an answer.
    /// </summary>
    public async Task Keep(JsonObject plan, CancellationToken cancellationToken)
    {
        var json = plan.ToJsonString();
        var id = Convert.ToHexStringLower(SHA256.HashData(Encoding.UTF8.GetBytes(json)), 0, 6);
        await store.KeepAsync(key, id, json, cancellationToken);
        plan.Insert(0, Id, id);
    }

    /// <summary>A plan that was given back, as the engine made it.</summary>
    public static JsonNode WithoutId(JsonNode plan)
    {
        (plan as JsonObject)?.Remove(Id);
        return plan;
    }

    public async Task<JsonNode?> Find(string id, CancellationToken cancellationToken) =>
        await store.FindAsync(key, id.Trim(), cancellationToken) is { } plan ? JsonNode.Parse(plan) : null;
}
