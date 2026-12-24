using System.Text.Json.Nodes;
using Xunit;

namespace Textree.Tests;

public sealed class StoredTreeTests
{
    private static CancellationToken Ct => TestContext.Current.CancellationToken;

    private static MemoryKnowledgeStore Store() => new MemoryKnowledgeStore("notes")
        .Write("index.md", "# Index\n\nSee [trip](notes/trip.md) and ![map](notes/map.png).\n")
        .Write("notes/trip.md", "﻿# 여행 🌱\r\n\r\nBack to [[index]].\r\n")
        .Write("notes/map.png", new byte[] { 0x89, 0xFF });

    private static JsonObject Move(string from, string to) => new() { ["op"] = "move", ["from"] = from, ["to"] = to };

    private static async Task<Dictionary<string, string>> Texts(IKnowledgeStore store)
    {
        var paths = (await store.ListAsync(Ct)).Select(n => n.Path).ToList();
        return (await store.ReadAsync(paths, Ct)).Where(d => d.Path.EndsWith(".md", StringComparison.Ordinal))
            .ToDictionary(d => d.Path, d => System.Text.Encoding.UTF8.GetString(d.Content.Span));
    }

    [Fact]
    public async Task Plans_on_what_it_read_and_commits_to_the_store()
    {
        var store = Store();
        var tree = await StoredTree.ReadAsync(store, Ct);
        Assert.Empty(tree.Check().Value!["broken"]!.AsArray());

        var plan = tree.Plan(Move("notes", "places"));
        Assert.True(plan.Ok, plan.Error?.Message);
        Assert.Contains("notes/trip.md", (await Texts(store)).Keys);

        var applied = await tree.ApplyAsync(plan.Value!, Ct);
        Assert.True(applied.Ok, applied.Error?.Message);
        Assert.Equal(["applied"], applied.Value!.AsObject().Select(p => p.Key));
        var texts = await Texts(store);
        Assert.Equal("# Index\n\nSee [trip](places/trip.md) and ![map](places/map.png).\n", texts["index.md"]);
        // A document that only moved has the bytes it had.
        Assert.Equal("﻿# 여행 🌱\r\n\r\nBack to [[index]].\r\n", texts["places/trip.md"]);
    }

    [Fact]
    public async Task A_change_between_reading_and_committing_is_caught_by_the_store()
    {
        var store = Store();
        var tree = await StoredTree.ReadAsync(store, Ct);
        var plan = tree.Plan(Move("index.md", "start.md")).Value!;
        store.Write("new.md", "[[index]]\n");
        var before = await Texts(store);

        // The tree still holds what it read, so only the store can tell.
        var late = await tree.ApplyAsync(plan, Ct);
        Assert.Equal(new EngineError("stale", "stale: new.md\nthe folder changed since the plan was made; nothing was written\n"), late.Error);
        // Read again, the engine tells.
        var again = await (await StoredTree.ReadAsync(store, Ct)).ApplyAsync(plan, Ct);
        Assert.Equal(late.Error, again.Error);
        Assert.Equal(before, await Texts(store));
    }

    [Fact]
    public async Task A_plan_that_was_changed_does_not_reach_the_store()
    {
        var store = Store();
        var tree = await StoredTree.ReadAsync(store, Ct);
        var plan = tree.Plan(Move("notes/trip.md", "trip.md")).Value!;
        plan["writes"]![0]!["content"] = "gone";
        Assert.Equal("refused", (await tree.ApplyAsync(plan, Ct)).Error!.Kind);
        Assert.Contains("notes/trip.md", (await Texts(store)).Keys);
    }

    [Fact]
    public async Task What_is_kept_is_left_alone_when_planning_and_when_applying()
    {
        var store = Store();
        var tree = await StoredTree.ReadAsync(store, Ct);
        var before = await Texts(store);
        var plan = tree.Plan(Move("notes/trip.md", "trip.md")).Value!;
        tree.Keep = ["notes"];
        const string Reason = "refused [keep] notes/trip.md: is in notes, which is to be left as it is\n";
        Assert.Equal(new EngineError("refused", Reason), tree.Plan(Move("notes/trip.md", "trip.md")).Error);
        Assert.Equal(new EngineError("refused", Reason), (await tree.ApplyAsync(plan, Ct)).Error);
        Assert.Equal(before, await Texts(store));

        // What a policy keeps is kept besides.
        var policy = new JsonObject { ["keep"] = new JsonArray("index.md") };
        Assert.Contains("[keep] index.md", tree.Plan(Move("index.md", "start.md"), policy).Error!.Message);
        Assert.Contains("[keep] notes", tree.Plan(Move("notes", "places"), policy).Error!.Message);
        Assert.Single(policy["keep"]!.AsArray());

        tree.Keep = ["index.md"];
        Assert.True((await tree.ApplyAsync(plan, Ct)).Ok);
    }

    [Fact]
    public async Task Holds_a_change_to_its_limits_when_it_is_planned_and_when_it_is_applied()
    {
        var store = new MemoryKnowledgeStore("limits").Write("a.md", "# A\n").Write("b.md", "See [[a]].\n");
        var tree = await StoredTree.ReadAsync(store, Ct);
        var before = await Texts(store);
        var plan = tree.Plan(Move("a.md", "c.md")).Value!;
        tree.MaxTouched = 1;
        const string Touched = "refused [I4] c.md: would touch 2 nodes, the limit is 1\n";
        Assert.Equal(Touched, tree.Plan(Move("a.md", "c.md")).Error!.Message);
        Assert.Equal(Touched, (await tree.ApplyAsync(plan, Ct)).Error!.Message);
        // Of two limits the lower one holds, whoever set it.
        Assert.Equal(Touched, tree.Plan(Move("a.md", "c.md"), new JsonObject { ["max_touched"] = 50 }).Error!.Message);
        Assert.Contains("the limit is 0", tree.Plan(Move("a.md", "c.md"), new JsonObject { ["max_touched"] = 0 }).Error!.Message);

        tree.MaxTouched = null;
        tree.MaxBytes = 0;
        Assert.Contains("the limit is 0", tree.Plan(Move("a.md", "c.md")).Error!.Message);
        Assert.False((await tree.ApplyAsync(plan, Ct)).Ok);
        Assert.Equal(before, await Texts(store));
        tree.MaxBytes = null;
        Assert.True((await tree.ApplyAsync(plan, Ct)).Ok);
    }

    [Fact]
    public async Task Tells_where_links_from_outside_have_to_point()
    {
        var store = new MemoryKnowledgeStore("split").Write("b.md", "# B\n\n## Two\n\ny\n").Write("c.md", "# C\n");
        var tree = await StoredTree.ReadAsync(store, Ct);
        var plan = tree.Plan(new JsonObject { ["op"] = "split", ["path"] = "b.md", ["level"] = 2 }).Value!;
        JsonArray Links() => new(new JsonObject { ["path"] = "b.md", ["heading"] = "two" }, new JsonObject { ["path"] = "c.md" });
        var followed = tree.Follow(plan, Links());
        Assert.True(followed.Ok, followed.Error?.Message);
        Assert.True(JsonNode.DeepEquals(
            JsonNode.Parse("""{"links":[{"link":{"path":"b.md","heading":"two"},"fate":"moved","to":{"path":"b/two.md","heading":"two"}},{"link":{"path":"c.md"},"fate":"same","to":{"path":"c.md"}}]}"""),
            followed.Value), followed.Value!.ToJsonString());
        // Asked too late, the plan is no longer one for these documents.
        Assert.True((await tree.ApplyAsync(plan, Ct)).Ok);
        Assert.Equal("stale", (await StoredTree.ReadAsync(store, Ct)).Follow(plan, Links()).Error!.Kind);
    }

    [Fact]
    public async Task A_document_that_changes_while_the_store_is_read_is_read_again()
    {
        var store = new Wrapped(Store());
        store.BeforeRead = () =>
        {
            store.BeforeRead = null;
            store.Inner.Write("index.md", "# Later\n");
        };
        var tree = await StoredTree.ReadAsync(store, Ct);
        Assert.Equal("# Later\n", tree.ReadDocument("index.md").Value!["text"]!.GetValue<string>());

        store.BeforeRead = () => store.Inner.Write("index.md", "# Again\n");
        await Assert.ThrowsAsync<InvalidOperationException>(async () => await StoredTree.ReadAsync(store, Ct));
    }

    [Fact]
    public async Task What_is_a_document_is_told_as_the_engine_tells_it()
    {
        var store = Store();
        string[] documents = ["UPPER.MD", "Mixed.Md", "a.b.md", "한글.md", "x/ .md"];
        string[] assets = ["x.mdx", "x.md.bak", "LICENSE", "md", "folder.md.d/file", "xmd", "x.markdown"];
        foreach (var path in documents.Concat(assets))
        {
            store.Write(path, "text\n");
        }
        var graph = (await StoredTree.ReadAsync(store, Ct)).Graph();
        Assert.True(graph.Ok, graph.Error?.Message);
        var read = graph.Value!["documents"]!.AsArray().Select(d => d!["path"]!.GetValue<string>());
        Assert.Equal(documents.Concat(["index.md", "notes/trip.md"]).Order(StringComparer.Ordinal), read.Order(StringComparer.Ordinal));
    }

    [Fact]
    public async Task An_empty_store_is_an_empty_hierarchy_that_can_be_added_to()
    {
        var store = new MemoryKnowledgeStore("empty");
        var tree = await StoredTree.ReadAsync(store, Ct);
        var plan = tree.Plan(new JsonObject { ["op"] = "add", ["path"] = "a/first.md", ["content"] = "# First\n" });
        Assert.True((await tree.ApplyAsync(plan.Value!, Ct)).Ok);
        Assert.Equal("# First\n", (await Texts(store))["a/first.md"]);
    }
}

/// <summary>A store that keeps the contract, or breaks it in one way.</summary>
internal sealed class Wrapped(MemoryKnowledgeStore inner) : IKnowledgeStore
{
    public MemoryKnowledgeStore Inner => inner;
    public Action? BeforeRead { get; set; }
    public Func<StoreChanges, StoreChanges>? Commits { get; init; }
    public Func<StoredNode, StoredNode>? Lists { get; init; }
    public Func<StoreChanges, Task>? CheckedOutsideTheLock { get; init; }
    public string Key => inner.Key;

    public async ValueTask<IReadOnlyList<StoredNode>> ListAsync(CancellationToken ct) =>
        [.. (await inner.ListAsync(ct)).Select(n => Lists?.Invoke(n) ?? n)];

    public async ValueTask<IReadOnlyList<StoredDocument>> ReadAsync(IReadOnlyCollection<string> paths, CancellationToken ct)
    {
        BeforeRead?.Invoke();
        return [.. (await inner.ReadAsync(paths, ct)).Select(d => d with { Version = Lists?.Invoke(new(d.Path, d.Version)).Version ?? d.Version })];
    }

    public async ValueTask<CommitResult> CommitAsync(StoreChanges changes, CancellationToken ct)
    {
        if (Commits is null)
        {
            return await inner.CommitAsync(changes, ct);
        }
        // Compared by this store, or not, and then written without comparing.
        var now = await inner.ListAsync(ct);
        if (Commits(changes).StaleAgainst(now) is { Count: > 0 } stale)
        {
            return CommitResult.Stale(stale);
        }
        await (CheckedOutsideTheLock?.Invoke(changes) ?? Task.CompletedTask);
        return await inner.CommitAsync(changes with { Expected = [.. (await inner.ListAsync(ct)).Select(n => new ExpectedNode(n.Path, n.Version))] }, ct);
    }
}

public sealed class KnowledgeStoreCheckTests
{
    private static MemoryKnowledgeStore Holding(IReadOnlyDictionary<string, byte[]> files)
    {
        var store = new MemoryKnowledgeStore("check");
        foreach (var (path, content) in files)
        {
            store.Write(path, content);
        }
        return store;
    }

    private static Task<IReadOnlyList<string>> Check(Func<MemoryKnowledgeStore, IKnowledgeStore> make) =>
        KnowledgeStoreCheck.RunAsync((files, _) => new(make(Holding(files))), TestContext.Current.CancellationToken);

    [Fact]
    public async Task Finds_nothing_wrong_with_a_store_that_keeps_the_contract() => Assert.Empty(await Check(s => s));

    [Fact]
    public async Task Finds_a_store_that_compares_only_the_documents_it_writes()
    {
        var problems = await Check(s => new Wrapped(s)
        {
            Commits = c => c with { Expected = [.. s.ListAsync(default).Result.Select(n => c.Expected.FirstOrDefault(e => e.Path == n.Path && c.Puts.Any(p => p.Path == n.Path)) ?? new ExpectedNode(n.Path, null))] },
        });
        Assert.Contains(problems, p => p.StartsWith("writes nothing over another version:", StringComparison.Ordinal));
        Assert.Contains(problems, p => p.StartsWith("writes nothing when there is a node more:", StringComparison.Ordinal));
        Assert.Contains(problems, p => p.StartsWith("lets one of several commits at once through:", StringComparison.Ordinal));
    }

    [Fact]
    public async Task Finds_a_store_that_compares_before_its_transaction()
    {
        var problems = await Check(s => new Wrapped(s) { Commits = c => c, CheckedOutsideTheLock = _ => Task.Delay(100) });
        Assert.StartsWith("lets one of several commits at once through:", Assert.Single(problems), StringComparison.Ordinal);
    }

    [Fact]
    public async Task Finds_versions_that_do_not_stay_or_stand_for_two_texts()
    {
        var n = 0;
        Assert.Contains(await Check(s => new Wrapped(s) { Lists = node => node with { Version = $"{Interlocked.Increment(ref n)}" } }),
            p => p.StartsWith("keeps versions while nothing changes:", StringComparison.Ordinal));
        // A version that is the length of the text: the same for texts that differ.
        Assert.Contains("never uses a version again for other content: version 5 stood for two different texts",
            await Check(s => new LengthAsVersion(s)));
    }

    [Fact]
    public async Task Finds_a_store_that_drops_part_of_the_changes()
    {
        var problems = await Check(s => new DropsRenames(s));
        Assert.Contains(problems, p => p.StartsWith("makes all changes at once:", StringComparison.Ordinal));
    }

    private sealed class LengthAsVersion(MemoryKnowledgeStore inner) : IKnowledgeStore
    {
        public string Key => inner.Key;

        public async ValueTask<IReadOnlyList<StoredNode>> ListAsync(CancellationToken ct)
        {
            var nodes = await inner.ListAsync(ct);
            return [.. (await ReadAsync([.. nodes.Select(n => n.Path)], ct)).Select(d => new StoredNode(d.Path, d.Version))];
        }

        public async ValueTask<IReadOnlyList<StoredDocument>> ReadAsync(IReadOnlyCollection<string> paths, CancellationToken ct) =>
            [.. (await inner.ReadAsync(paths, ct)).Select(d => d with { Version = $"{d.Content.Length}" })];

        public async ValueTask<CommitResult> CommitAsync(StoreChanges changes, CancellationToken ct) =>
            changes.StaleAgainst(await ListAsync(ct)) is { Count: > 0 } stale
                ? CommitResult.Stale(stale)
                : await inner.CommitAsync(changes with { Expected = [.. (await inner.ListAsync(ct)).Select(n => new ExpectedNode(n.Path, n.Version))] }, ct);
    }

    private sealed class DropsRenames(MemoryKnowledgeStore inner) : IKnowledgeStore
    {
        public string Key => inner.Key;
        public ValueTask<IReadOnlyList<StoredNode>> ListAsync(CancellationToken ct) => inner.ListAsync(ct);
        public ValueTask<IReadOnlyList<StoredDocument>> ReadAsync(IReadOnlyCollection<string> paths, CancellationToken ct) => inner.ReadAsync(paths, ct);
        public ValueTask<CommitResult> CommitAsync(StoreChanges changes, CancellationToken ct) => inner.CommitAsync(changes with { Renames = [] }, ct);
    }
}
