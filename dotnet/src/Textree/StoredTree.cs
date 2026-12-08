using System.Text;
using System.Text.Encodings.Web;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace Textree;

/// <summary>
/// The documents of an <see cref="IKnowledgeStore"/> as they were when they were read, seen through the Textree engine.
/// Read it anew for each piece of work: it does not follow the store, and a plan it applies is checked against the store.
/// </summary>
public sealed class StoredTree : DocumentTree
{
    private const int Attempts = 5;
    private static readonly UTF8Encoding Strict = new(encoderShouldEmitUTF8Identifier: false, throwOnInvalidBytes: true);
    private static readonly JsonWriterOptions AsWritten = new() { Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping };
    private readonly IKnowledgeStore _store;

    private StoredTree(IKnowledgeStore store, string place)
    {
        _store = store;
        Place = place;
    }

    /// <summary>The key of the store.</summary>
    public override string Key => _store.Key;

    private protected override string Place { get; }

    /// <summary>Reads every document of a store. One that changes in between is read again.</summary>
    /// <exception cref="InvalidOperationException">The store gave versions that did not agree, several times over.</exception>
    public static async ValueTask<StoredTree> ReadAsync(IKnowledgeStore store, CancellationToken cancellationToken = default)
    {
        for (var attempt = 0; attempt < Attempts; attempt++)
        {
            var nodes = await store.ListAsync(cancellationToken).ConfigureAwait(false);
            var listed = nodes.Where(n => IsDocument(n.Path)).ToList();
            IReadOnlyList<StoredDocument> read = listed.Count == 0
                ? []
                : await store.ReadAsync([.. listed.Select(n => n.Path)], cancellationToken).ConfigureAwait(false);
            var documents = new Dictionary<string, StoredDocument>(StringComparer.Ordinal);
            foreach (var document in read)
            {
                documents[document.Path] = document;
            }
            if (listed.All(n => documents.TryGetValue(n.Path, out var d) && d.Version == n.Version))
            {
                return new StoredTree(store, Snapshot(listed.Select(n => documents[n.Path]), nodes.Where(n => !IsDocument(n.Path))));
            }
        }
        throw new InvalidOperationException("The store kept changing while it was read, or lists other versions than it reads.");
    }

    /// <inheritdoc/>
    public override async ValueTask<EngineResult> ApplyAsync(JsonNode plan, CancellationToken cancellationToken = default)
    {
        var checkedPlan = Call("apply", new JsonObject { ["plan"] = plan.DeepClone() });
        if (checkedPlan.Value is not { } value)
        {
            return checkedPlan;
        }
        var result = await _store.CommitAsync(Changes(value["changes"]!), cancellationToken).ConfigureAwait(false);
        return result.Changed.Count == 0
            ? new EngineResult(new JsonObject { ["applied"] = value["applied"]!.DeepClone() }, null)
            : new EngineResult(null, new EngineError("stale", string.Concat(result.Changed.Select(p => $"stale: {p}\n"))
                + "the folder changed since the plan was made; nothing was written\n"));
    }

    /// <summary>Whether a path names a document, by the engine's rule.</summary>
    internal static bool IsDocument(string path)
    {
        var name = path.AsSpan(path.LastIndexOf('/') + 1);
        return name.Length > 3 && name.EndsWith(".md", StringComparison.OrdinalIgnoreCase);
    }

    private static string Snapshot(IEnumerable<StoredDocument> documents, IEnumerable<StoredNode> assets)
    {
        var buffer = new System.Buffers.ArrayBufferWriter<byte>();
        using (var json = new Utf8JsonWriter(buffer, AsWritten))
        {
            json.WriteStartObject();
            json.WriteStartArray("documents");
            foreach (var document in documents)
            {
                json.WriteStartObject();
                json.WriteString("path", document.Path);
                json.WriteString("version", document.Version);
                json.WriteString("text", TextOf(document.Content.Span));
                json.WriteEndObject();
            }
            json.WriteEndArray();
            json.WriteStartArray("assets");
            foreach (var asset in assets)
            {
                json.WriteStartObject();
                json.WriteString("path", asset.Path);
                json.WriteString("version", asset.Version);
                json.WriteEndObject();
            }
            json.WriteEndArray();
            json.WriteEndObject();
        }
        return "\"snapshot\":" + Encoding.UTF8.GetString(buffer.WrittenSpan);
    }

    /// <summary>The text of a document, a byte order mark included; null when the bytes are not UTF-8.</summary>
    private static string? TextOf(ReadOnlySpan<byte> content)
    {
        try
        {
            return Strict.GetString(content);
        }
        catch (DecoderFallbackException)
        {
            return null;
        }
    }

    private static StoreChanges Changes(JsonNode changes) => new(
        [.. changes["expected"]!.AsArray().Select(e => new ExpectedNode(Text(e!, "path"), e!["version"]?.GetValue<string>()))],
        [.. changes["renames"]!.AsArray().Select(r => new StoreRename(Text(r!, "from"), Text(r!, "to")))],
        [.. changes["puts"]!.AsArray().Select(p => new StorePut(Text(p!, "path"), Text(p!, "content")))],
        [.. changes["deletes"]!.AsArray().Select(d => d!.GetValue<string>())]);

    private static string Text(JsonNode node, string name) => node[name]!.GetValue<string>();
}
