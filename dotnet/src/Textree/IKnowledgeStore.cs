namespace Textree;

/// <summary>
/// A store that holds a hierarchy of Markdown documents — a database, say. You implement it; the engine works on what
/// you read from it and hands you what to commit. <see cref="KnowledgeStoreCheck"/> tests an implementation.
/// </summary>
/// <remarks>
/// <para>Paths are relative and <c>/</c>-separated, with no piece that starts with a dot. A path that ends in <c>.md</c>
/// is a document; anything else is an asset (an image, an attachment), whose bytes are never asked for. Folders follow
/// from the paths.</para>
/// <para>A version is any text that says which state of a node this is. While a node does not change, its version is
/// the same whenever it is asked for; and a version is never used again for other content, also not after a change
/// was taken back. A row version or a hash of the content will do.</para>
/// </remarks>
public interface IKnowledgeStore
{
    /// <summary>
    /// Names this hierarchy among those the program works with. Plans are kept apart by it: two stores with the same key
    /// have to be the same documents.
    /// </summary>
    string Key { get; }

    /// <summary>Every document and asset there is, in any order.</summary>
    ValueTask<IReadOnlyList<StoredNode>> ListAsync(CancellationToken cancellationToken);

    /// <summary>
    /// The documents at these paths, each with the version the bytes belong to. One that is gone by now is left out.
    /// </summary>
    ValueTask<IReadOnlyList<StoredDocument>> ReadAsync(IReadOnlyCollection<string> paths, CancellationToken cancellationToken);

    /// <summary>
    /// Makes all of the changes or none. In one transaction that lets no other change to this hierarchy in — a lock
    /// on its documents is not enough, since it would let a new one in — compare what is there with
    /// <see cref="StoreChanges.StaleAgainst"/>; if that names anything, write nothing and return
    /// <see cref="CommitResult.Stale"/> with it, else make the changes.
    /// </summary>
    ValueTask<CommitResult> CommitAsync(StoreChanges changes, CancellationToken cancellationToken);
}

/// <summary>A document or an asset as a store lists it.</summary>
/// <param name="Path">Where it is.</param>
/// <param name="Version">Which state of it this is.</param>
public sealed record StoredNode(string Path, string Version);

/// <summary>A document as a store holds it.</summary>
/// <param name="Path">Where it is.</param>
/// <param name="Version">The version these bytes belong to.</param>
/// <param name="Content">Its bytes: Markdown in UTF-8.</param>
public sealed record StoredDocument(string Path, string Version, ReadOnlyMemory<byte> Content);

/// <summary>A node that has to be there for a change to be made.</summary>
/// <param name="Path">Where it is.</param>
/// <param name="Version">The version it has to have, or null when it only has to be there.</param>
public sealed record ExpectedNode(string Path, string? Version);

/// <summary>A document or an asset that goes on under another path: the same one, with its identity and history.</summary>
/// <param name="From">Its path before the change.</param>
/// <param name="To">Its path after it.</param>
public sealed record StoreRename(string From, string To);

/// <summary>The whole text of a document, new or not.</summary>
/// <param name="Path">Its path after the renames.</param>
/// <param name="Content">The text, to be stored as UTF-8 as it is.</param>
public sealed record StorePut(string Path, string Content);

/// <summary>What a store commits, all of it or none.</summary>
/// <param name="Expected">Every document and asset the plan was made with.</param>
/// <param name="Renames">Made all at once: a path can be left by one node and taken by another.</param>
/// <param name="Puts">Texts to write, at their paths after the renames.</param>
/// <param name="Deletes">Documents and assets to remove, at their paths before the renames.</param>
public sealed record StoreChanges(
    IReadOnlyList<ExpectedNode> Expected,
    IReadOnlyList<StoreRename> Renames,
    IReadOnlyList<StorePut> Puts,
    IReadOnlyList<string> Deletes)
{
    /// <summary>
    /// What is not as the plan was made with: nodes at another version, gone, or new. Empty when the changes can be made.
    /// </summary>
    /// <param name="current">Every document and asset there is, read inside the transaction that commits.</param>
    public IReadOnlyList<string> StaleAgainst(IEnumerable<StoredNode> current)
    {
        var expected = Expected.ToDictionary(e => e.Path, e => e.Version, StringComparer.Ordinal);
        var stale = new SortedSet<string>(StringComparer.Ordinal);
        foreach (var node in current)
        {
            if (!expected.Remove(node.Path, out var version) || (version is not null && version != node.Version))
            {
                stale.Add(node.Path);
            }
        }
        stale.UnionWith(expected.Keys);
        return [.. stale];
    }
}

/// <summary>How a commit went.</summary>
public sealed record CommitResult
{
    private CommitResult(IReadOnlyList<string> changed) => Changed = changed;

    /// <summary>The changes were made.</summary>
    public static CommitResult Committed { get; } = new([]);

    /// <summary>Nothing was written: these paths are not as the plan was made with.</summary>
    /// <param name="changed">What <see cref="StoreChanges.StaleAgainst"/> named; at least one path.</param>
    public static CommitResult Stale(IReadOnlyList<string> changed) =>
        changed.Count > 0 ? new(changed) : throw new ArgumentException("A stale commit names what changed.", nameof(changed));

    /// <summary>The paths that kept the changes from being made; empty when they were made.</summary>
    public IReadOnlyList<string> Changed { get; }
}
