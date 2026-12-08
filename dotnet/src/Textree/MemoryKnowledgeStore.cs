using System.Globalization;
using System.Text;

namespace Textree;

/// <summary>An <see cref="IKnowledgeStore"/> in memory: for tests, and to read as an example of what a store does.</summary>
public sealed class MemoryKnowledgeStore : IKnowledgeStore
{
    private readonly Lock _lock = new();
    private Dictionary<string, (string Version, ReadOnlyMemory<byte> Content)> _nodes = new(StringComparer.Ordinal);
    private long _lastVersion;

    /// <summary>An empty store.</summary>
    public MemoryKnowledgeStore(string key) => Key = key;

    /// <inheritdoc/>
    public string Key { get; }

    /// <summary>Writes a document or an asset, as someone else who uses the store would.</summary>
    public MemoryKnowledgeStore Write(string path, ReadOnlyMemory<byte> content)
    {
        lock (_lock)
        {
            _nodes[path] = (NextVersion(), content);
        }
        return this;
    }

    /// <summary>Writes a document, as someone else who uses the store would.</summary>
    public MemoryKnowledgeStore Write(string path, string text) => Write(path, Encoding.UTF8.GetBytes(text));

    /// <inheritdoc/>
    public ValueTask<IReadOnlyList<StoredNode>> ListAsync(CancellationToken cancellationToken)
    {
        lock (_lock)
        {
            return new(List());
        }
    }

    /// <inheritdoc/>
    public ValueTask<IReadOnlyList<StoredDocument>> ReadAsync(IReadOnlyCollection<string> paths, CancellationToken cancellationToken)
    {
        lock (_lock)
        {
            return new([.. paths.Where(_nodes.ContainsKey).Select(p => new StoredDocument(p, _nodes[p].Version, _nodes[p].Content))]);
        }
    }

    /// <inheritdoc/>
    public ValueTask<CommitResult> CommitAsync(StoreChanges changes, CancellationToken cancellationToken)
    {
        // The lock is the transaction: nobody else reads or writes until all of it is done.
        lock (_lock)
        {
            if (changes.StaleAgainst(List()) is { Count: > 0 } stale)
            {
                return new(CommitResult.Stale(stale));
            }
            var renames = changes.Renames.ToDictionary(r => r.From, r => r.To, StringComparer.Ordinal);
            var deletes = changes.Deletes.ToHashSet(StringComparer.Ordinal);
            var after = _nodes
                .Where(n => !deletes.Contains(n.Key))
                .ToDictionary(n => renames.GetValueOrDefault(n.Key, n.Key), n => n.Value, StringComparer.Ordinal);
            foreach (var put in changes.Puts)
            {
                after[put.Path] = (NextVersion(), Encoding.UTF8.GetBytes(put.Content));
            }
            _nodes = after;
            return new(CommitResult.Committed);
        }
    }

    private StoredNode[] List() => [.. _nodes.Select(n => new StoredNode(n.Key, n.Value.Version))];

    private string NextVersion() => (++_lastVersion).ToString(CultureInfo.InvariantCulture);
}
