using System.Text.Json;
using System.Text.Json.Nodes;

namespace Textree;

/// <summary>
/// A folder of Markdown documents, seen through the Textree engine. Every method reads the folder
/// as it is at the time of the call. Nothing is written except by <see cref="Apply"/>.
/// </summary>
public sealed class Folder : DocumentTree
{
    /// <summary>Opens a folder. Nothing is read until a method is called.</summary>
    /// <param name="root">The folder that holds the documents.</param>
    public Folder(string root)
    {
        Root = root;
        Place = $"\"root\":{JsonSerializer.Serialize(root)}";
    }

    /// <summary>The folder.</summary>
    public string Root { get; }

    /// <summary>The folder, as it was given.</summary>
    public override string Key => Root;

    private protected override string Place { get; }

    /// <summary>
    /// Writes a plan, only if nothing it read has changed and it is exactly what its operations
    /// give on the folder now.
    /// </summary>
    public EngineResult Apply(JsonNode plan) => Call("apply", new JsonObject { ["plan"] = plan.DeepClone() });

    /// <inheritdoc cref="Apply"/>
    public override ValueTask<EngineResult> ApplyAsync(JsonNode plan, CancellationToken cancellationToken = default) => new(Apply(plan));
}
