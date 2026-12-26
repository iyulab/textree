using System.Security.Cryptography;
using System.Text;
using System.Text.Json.Nodes;

namespace Textree.Mcp;

/// <summary>The plans kept for the documents of one call.</summary>
internal sealed class Plans(IPlanStore store, DocumentTree tree)
{
    private const string Id = "plan_id";
    private const string Compared = "compared";

    /// <summary>Estimated tokens a plan may take in an answer; a larger one is shortened.</summary>
    private const long Room = 3000;

    /// <summary>Estimated tokens what became of a text may take beside it.</summary>
    private const long ComparedRoom = 3000;

    /// <summary>
    /// Keeps a plan and gives it as an answer has it: led by the id it is kept under, and shortened when it is large. The id
    /// is in the plan and not beside it because a client may show its model only the structured content of an answer. With
    /// the text the plan files, the answer also says what became of it; the text itself is not kept.
    /// </summary>
    public async Task<JsonObject> Keep(JsonObject plan, string? source, CancellationToken cancellationToken)
    {
        var shown = DocumentTree.ShowPlan(plan, Room).Value!.AsObject();
        var kept = plan;
        if (!string.IsNullOrWhiteSpace(source) && tree.Compare(plan, source, ComparedRoom).Value is JsonObject compared)
        {
            compared["source"] = Convert.ToHexStringLower(SHA256.HashData(Encoding.UTF8.GetBytes(source)));
            kept = plan.DeepClone().AsObject();
            kept[Compared] = new JsonObject { ["placed"] = compared["placed"]!.DeepClone(), ["source"] = compared["source"]!.DeepClone() };
            shown.Insert(0, Compared, compared);
        }
        var json = kept.ToJsonString();
        var id = Convert.ToHexStringLower(SHA256.HashData(Encoding.UTF8.GetBytes(json)), 0, 6);
        await store.KeepAsync(tree.Key, id, json, cancellationToken);
        shown.Insert(0, Id, id);
        return shown;
    }

    /// <summary>Whether a plan that was given back is only what was shown of a large one.</summary>
    public static bool IsShortened(JsonNode plan) => (plan as JsonObject)?.ContainsKey("left_out") == true;

    /// <summary>A plan that was given back, as the engine made it.</summary>
    public static JsonNode AsMade(JsonNode plan)
    {
        (plan as JsonObject)?.Remove(Id);
        (plan as JsonObject)?.Remove(Compared);
        return plan;
    }

    /// <summary>A plan that is kept, and where the sentences of the text it files go.</summary>
    public async Task<(JsonNode Plan, JsonObject? Text)?> Find(string id, CancellationToken cancellationToken)
    {
        if (await store.FindAsync(tree.Key, id.Trim(), cancellationToken) is not { } json)
        {
            return null;
        }
        var plan = JsonNode.Parse(json)!;
        var text = plan[Compared]?.DeepClone().AsObject();
        return (AsMade(plan), text);
    }
}
