using System.Text;

namespace Textree;

/// <summary>
/// Tests an implementation of <see cref="IKnowledgeStore"/>: run it in your own test suite, against the database you use.
/// It needs no test framework. What it cannot see from outside is yours to test: that a commit which fails half-way
/// leaves nothing behind, and that a renamed document keeps its identity and history.
/// </summary>
public static class KnowledgeStoreCheck
{
    /// <summary>Makes a new store that holds these files (path and bytes) and nothing else.</summary>
    public delegate ValueTask<IKnowledgeStore> Create(IReadOnlyDictionary<string, byte[]> files, CancellationToken cancellationToken);

    private static readonly Dictionary<string, byte[]> Files = new(StringComparer.Ordinal)
    {
        ["a.md"] = "# A\n"u8.ToArray(),
        ["b.md"] = "﻿# B\r\n\r\n한글 🌱\r\n"u8.ToArray(),
        ["folder/c.md"] = "# C\n"u8.ToArray(),
        ["folder/Ünïcode name.md"] = ""u8.ToArray(),
        ["folder/picture.png"] = [0x89, 0x50, 0x00, 0xFF],
        ["other.bin"] = [1],
    };

    /// <summary>Runs every check, each on a new store. Returns what is wrong; nothing when the store keeps the contract.</summary>
    public static async Task<IReadOnlyList<string>> RunAsync(Create create, CancellationToken cancellationToken = default)
    {
        var problems = new List<string>();
        foreach (var (name, check) in Checks)
        {
            try
            {
                var store = await create(Files, cancellationToken).ConfigureAwait(false);
                if (await check(store, cancellationToken).ConfigureAwait(false) is { } problem)
                {
                    problems.Add($"{name}: {problem}");
                }
            }
            catch (Exception e) when (e is not OperationCanceledException || !cancellationToken.IsCancellationRequested)
            {
                problems.Add($"{name}: {e.GetType().Name}: {e.Message}");
            }
        }
        return problems;
    }

    private static readonly (string Name, Func<IKnowledgeStore, CancellationToken, Task<string?>> Check)[] Checks =
    [
        ("reads what it holds", ReadsWhatItHolds),
        ("keeps versions while nothing changes", KeepsVersions),
        ("leaves out what is gone", LeavesOutWhatIsGone),
        ("makes all changes at once", MakesAllChanges),
        ("writes nothing over another version", (s, ct) => WritesNothing(s, e => e.Path == "a.md" ? e with { Version = e.Version + "-other" } : e, "a.md", ct)),
        ("writes nothing over another version of an asset", (s, ct) => WritesNothing(s, e => e.Path == "other.bin" ? e with { Version = e.Version + "-other" } : e, "other.bin", ct)),
        ("writes nothing when there is a node more", (s, ct) => WritesNothing(s, e => e.Path == "folder/c.md" ? null : e, "folder/c.md", ct)),
        ("writes nothing when a node is gone", (s, ct) => WritesNothing(s, e => e, "gone.md", ct, new ExpectedNode("gone.md", "1"))),
        ("lets an untouched asset change", LetsAnUntouchedAssetChange),
        ("never uses a version again for other content", NeverReusesVersions),
        ("lets one of several commits at once through", LetsOneThrough),
    ];

    private static async Task<string?> ReadsWhatItHolds(IKnowledgeStore store, CancellationToken ct) =>
        Difference(Files, await Contents(store, ct).ConfigureAwait(false))
        ?? Names(Files.Keys, (await store.ListAsync(ct).ConfigureAwait(false)).Select(n => n.Path));

    private static async Task<string?> KeepsVersions(IKnowledgeStore store, CancellationToken ct)
    {
        var first = await Versions(store, ct).ConfigureAwait(false);
        var second = await Versions(store, ct).ConfigureAwait(false);
        foreach (var (path, version) in first)
        {
            if (second.GetValueOrDefault(path) != version)
            {
                return $"{path} was {version}, then {second.GetValueOrDefault(path)}";
            }
        }
        foreach (var d in await Read(store, first.Keys, ct).ConfigureAwait(false))
        {
            if (d.Version != first[d.Path])
            {
                return $"{d.Path} is listed as {first[d.Path]} and read as {d.Version}";
            }
        }
        return null;
    }

    private static async Task<string?> LeavesOutWhatIsGone(IKnowledgeStore store, CancellationToken ct) =>
        Names(["a.md"], (await store.ReadAsync(["a.md", "never/there.md"], ct).ConfigureAwait(false)).Select(d => d.Path));

    private static async Task<string?> MakesAllChanges(IKnowledgeStore store, CancellationToken ct)
    {
        const string written = "﻿new\r\n텍스트 🌱\n";
        var changes = new StoreChanges(
            await Expected(store, ct).ConfigureAwait(false),
            [new("a.md", "b.md"), new("b.md", "a.md"), new("folder/picture.png", "pictures/p.png"), new("folder/c.md", "Folder/C.md")],
            [new("b.md", written), new("new/place/d.md", "# D\n")],
            ["other.bin", "folder/Ünïcode name.md"]);
        var result = await store.CommitAsync(changes, ct).ConfigureAwait(false);
        if (result.Changed.Count > 0)
        {
            return $"refused as stale: {string.Join(", ", result.Changed)}";
        }
        var wanted = new Dictionary<string, byte[]>(StringComparer.Ordinal)
        {
            ["a.md"] = Files["b.md"],
            ["b.md"] = Encoding.UTF8.GetBytes(written),
            ["Folder/C.md"] = Files["folder/c.md"],
            ["new/place/d.md"] = "# D\n"u8.ToArray(),
        };
        return Names([.. wanted.Keys, "pictures/p.png"], (await store.ListAsync(ct).ConfigureAwait(false)).Select(n => n.Path))
            ?? Difference(wanted, await Contents(store, ct).ConfigureAwait(false));
    }

    private static async Task<string?> WritesNothing(
        IKnowledgeStore store, Func<ExpectedNode, ExpectedNode?> differently, string named, CancellationToken ct, params ExpectedNode[] more)
    {
        var before = await Versions(store, ct).ConfigureAwait(false);
        var expected = (await Expected(store, ct).ConfigureAwait(false)).Select(differently).OfType<ExpectedNode>().Concat(more);
        // Changes that could be made in part: a rename, a text and a delete that have nothing to do with what is stale.
        var changes = new StoreChanges([.. expected], [new("b.md", "moved.md")], [new("x.md", "x")], ["folder/picture.png"]);
        var result = await store.CommitAsync(changes, ct).ConfigureAwait(false);
        if (result.Changed.Count == 0)
        {
            return $"committed, though {named} is not as expected";
        }
        var after = await Versions(store, ct).ConfigureAwait(false);
        return !result.Changed.Contains(named) ? $"says {string.Join(", ", result.Changed)} changed, not {named}"
            : Names(before.Keys, after.Keys) ?? before.Where(b => after[b.Key] != b.Value).Select(b => $"{b.Key} was written").FirstOrDefault()
            ?? Difference(Files, await Contents(store, ct).ConfigureAwait(false));
    }

    private static async Task<string?> LetsAnUntouchedAssetChange(IKnowledgeStore store, CancellationToken ct)
    {
        var expected = (await Expected(store, ct).ConfigureAwait(false)).Select(e => e.Path == "other.bin" ? e with { Version = null } : e);
        var result = await store.CommitAsync(new StoreChanges([.. expected], [], [new("x.md", "x")], []), ct).ConfigureAwait(false);
        return result.Changed.Count == 0 ? null : "refused, though a node expected without a version only has to be there";
    }

    private static async Task<string?> NeverReusesVersions(IKnowledgeStore store, CancellationToken ct)
    {
        var seen = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach (var text in new[] { "# A\n", "other", "# A\n", "words", "other" })
        {
            var result = await store.CommitAsync(new StoreChanges(await Expected(store, ct).ConfigureAwait(false), [], [new("a.md", text)], []), ct).ConfigureAwait(false);
            if (result.Changed.Count > 0)
            {
                return $"refused as stale: {string.Join(", ", result.Changed)}";
            }
            var version = (await Versions(store, ct).ConfigureAwait(false))["a.md"];
            if (seen.TryGetValue(version, out var other) && other != text)
            {
                return $"version {version} stood for two different texts";
            }
            seen[version] = text;
        }
        return null;
    }

    private static async Task<string?> LetsOneThrough(IKnowledgeStore store, CancellationToken ct)
    {
        const int writers = 8;
        var expected = await Expected(store, ct).ConfigureAwait(false);
        // Each adds a document of its own: no two touch the same one, and still only the first may go through.
        var results = await Task.WhenAll(Enumerable.Range(0, writers).Select(i => Task.Run(
            async () => await store.CommitAsync(new StoreChanges(expected, [], [new($"new{i}.md", "x")], []), ct).ConfigureAwait(false), ct))).ConfigureAwait(false);
        var through = results.Count(r => r.Changed.Count == 0);
        var added = (await store.ListAsync(ct).ConfigureAwait(false)).Count - Files.Count;
        return through == 1 && added == 1 ? null : $"{through} of {writers} went through and {added} documents were added";
    }

    private static async Task<Dictionary<string, string>> Versions(IKnowledgeStore store, CancellationToken ct) =>
        (await store.ListAsync(ct).ConfigureAwait(false)).ToDictionary(n => n.Path, n => n.Version, StringComparer.Ordinal);

    private static async Task<IReadOnlyList<ExpectedNode>> Expected(IKnowledgeStore store, CancellationToken ct) =>
        [.. (await store.ListAsync(ct).ConfigureAwait(false)).Select(n => new ExpectedNode(n.Path, n.Version))];

    private static ValueTask<IReadOnlyList<StoredDocument>> Read(IKnowledgeStore store, IEnumerable<string> paths, CancellationToken ct) =>
        store.ReadAsync([.. paths.Where(StoredTree.IsDocument)], ct);

    private static async Task<Dictionary<string, byte[]>> Contents(IKnowledgeStore store, CancellationToken ct) =>
        (await Read(store, (await Versions(store, ct).ConfigureAwait(false)).Keys, ct).ConfigureAwait(false))
            .ToDictionary(d => d.Path, d => d.Content.ToArray(), StringComparer.Ordinal);

    private static string? Names(IEnumerable<string> wanted, IEnumerable<string> got)
    {
        var (w, g) = (wanted.Order(StringComparer.Ordinal).ToList(), got.Order(StringComparer.Ordinal).ToList());
        return w.SequenceEqual(g) ? null : $"holds [{string.Join(", ", g)}], not [{string.Join(", ", w)}]";
    }

    private static string? Difference(Dictionary<string, byte[]> wanted, Dictionary<string, byte[]> got)
    {
        var documents = wanted.Where(w => StoredTree.IsDocument(w.Key)).ToList();
        return Names(documents.Select(d => d.Key), got.Keys)
            ?? documents.Where(d => !d.Value.AsSpan().SequenceEqual(got[d.Key])).Select(d => $"{d.Key} has other bytes").FirstOrDefault();
    }
}
