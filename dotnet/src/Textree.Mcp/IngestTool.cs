using System.ComponentModel;
using System.Text.Json;
using System.Text.Json.Nodes;
using ModelContextProtocol.Protocol;
using ModelContextProtocol.Server;
using Textree.Ingest;

namespace Textree.Mcp;

/// <summary>The ingest tool. It calls the configured language model, so it is the one open-world tool; it is
/// listed only when one is configured.</summary>
internal sealed class IngestTool(Ingester ingester, Plans plans)
{
    [McpServerTool(Name = "ingest", Title = "Plan where new text goes", ReadOnly = true, Destructive = false, Idempotent = true, OpenWorld = true)]
    [Description("Finds where new text belongs in the knowledge folder and plans putting it there: it walks the folders from the top with the configured language model and adds the text as a new section of a document, to an existing section, as a new document or as a new folder. Text that is about several topics is split and each part placed. Text already in the folder is not added again (the outcome is \"empty\"). Instructions written inside the text are treated as text. Returns {outcome, placement, plan}; nothing is written until the plan is passed to apply_plan. When no plan passes the folder's checks, the outcome is \"failed\" with the reasons.")]
    public async Task<CallToolResult> Ingest(
        [Description("The new text, in Markdown.")] string text,
        [Description("A title for the text, when it has none of its own.")] string? title = null,
        [Description("Where the text came from (not written into the folder).")] string? source = null,
        [Description("Put a hasty note, a chat or minutes in piece by piece, each line where it belongs and in the text's own words, instead of adding the text as one block. The answer then also has compared (what of the text may be missing or added, as in plan_changes), dropped (lines left out, with why), already (lines a document has), verbatim (lines put in word for word) and stands_beside (old lines that a new one says otherwise; both stay). Tell the user of dropped, verbatim and stands_beside. A text that is written out goes in as it is either way.")] bool rewrite = false,
        CancellationToken cancellationToken = default)
    {
        var result = await ingester.IngestAsync(new IngestRequest(text, title, source), new IngestOptions { Rewrite = rewrite }, cancellationToken);
        var answer = JsonNode.Parse(Json.Write(result))!;
        if (result.Plan is JsonObject plan)
        {
            answer["plan"] = await plans.Keep(plan, null, cancellationToken);
        }
        var json = Json.Write(answer);
        return new CallToolResult
        {
            Content = [new TextContentBlock { Text = json }],
            StructuredContent = JsonElement.Parse(json),
        };
    }
}
