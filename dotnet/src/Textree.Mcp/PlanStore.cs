namespace Textree.Mcp;

/// <summary>
/// Keeps plans, so that an agent applies one by a short id instead of writing it out again. Keeping a plan gives it no
/// standing: applying it runs the same checks. A plan that is no longer kept is made again, or sent whole.
/// </summary>
/// <remarks>Put one of your own in its place when several servers answer the same agent.</remarks>
public interface IPlanStore
{
    /// <summary>Keeps a plan.</summary>
    /// <param name="key">The <see cref="DocumentTree.Key"/> of the documents it was made for.</param>
    /// <param name="id">Its id. The same plan has the same id.</param>
    /// <param name="plan">The plan, as JSON.</param>
    /// <param name="cancellationToken">Cancels the call.</param>
    ValueTask KeepAsync(string key, string id, string plan, CancellationToken cancellationToken);

    /// <summary>The plan kept under this key and this id, or null. A plan kept under another key is never given.</summary>
    ValueTask<string?> FindAsync(string key, string id, CancellationToken cancellationToken);
}

/// <summary>The most recent plans of the most recently used hierarchies, in memory.</summary>
public sealed class MemoryPlanStore : IPlanStore
{
    private const int PlansKept = 64;
    private const int KeysKept = 256;
    private readonly Lock _lock = new();
    private readonly Recent<Recent<string>> _keys = new(KeysKept);

    /// <inheritdoc/>
    public ValueTask KeepAsync(string key, string id, string plan, CancellationToken cancellationToken)
    {
        lock (_lock)
        {
            var plans = _keys.Find(key) ?? new Recent<string>(PlansKept);
            plans.Put(id, plan);
            _keys.Put(key, plans);
        }
        return ValueTask.CompletedTask;
    }

    /// <inheritdoc/>
    public ValueTask<string?> FindAsync(string key, string id, CancellationToken cancellationToken)
    {
        lock (_lock)
        {
            return new(_keys.Find(key)?.Find(id));
        }
    }

    /// <summary>A few named values; the one put longest ago goes first.</summary>
    private sealed class Recent<T>(int kept) where T : class
    {
        private readonly LinkedList<(string Name, T Value)> _order = new();
        private readonly Dictionary<string, LinkedListNode<(string Name, T Value)>> _byName = new(StringComparer.Ordinal);

        public T? Find(string name) => _byName.GetValueOrDefault(name)?.Value.Value;

        public void Put(string name, T value)
        {
            if (_byName.Remove(name, out var old))
            {
                _order.Remove(old);
            }
            _byName[name] = _order.AddFirst((name, value));
            if (_order.Count > kept)
            {
                _byName.Remove(_order.Last!.Value.Name);
                _order.RemoveLast();
            }
        }
    }
}
