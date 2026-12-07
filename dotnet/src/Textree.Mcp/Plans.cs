using System.Security.Cryptography;
using System.Text;
using System.Text.Json.Nodes;
using ModelContextProtocol.Protocol;

namespace Textree.Mcp;

/// <summary>
/// The most recent plans, in memory, so that a plan can be applied by a short id instead of being written out
/// again by the model that asked for it. Keeping a plan gives it no standing: applying it runs the same checks.
/// </summary>
public sealed class Plans
{
    private const int Kept = 64;
    private readonly Lock _lock = new();
    private readonly LinkedList<(string Id, JsonNode Plan)> _plans = new();

    /// <summary>Keeps a plan and says under which id. The same plan has the same id.</summary>
    public TextContentBlock Keep(JsonNode plan)
    {
        var id = Convert.ToHexStringLower(SHA256.HashData(Encoding.UTF8.GetBytes(plan.ToJsonString())), 0, 6);
        lock (_lock)
        {
            Remove(id);
            _plans.AddFirst((id, plan.DeepClone()));
            if (_plans.Count > Kept)
            {
                _plans.RemoveLast();
            }
        }
        return new TextContentBlock { Text = $"plan_id: {id}" };
    }

    public JsonNode? Find(string id)
    {
        lock (_lock)
        {
            return _plans.FirstOrDefault(p => p.Id == id.Trim()).Plan;
        }
    }

    private void Remove(string id)
    {
        for (var node = _plans.First; node is not null; node = node.Next)
        {
            if (node.Value.Id == id)
            {
                _plans.Remove(node);
                return;
            }
        }
    }
}
