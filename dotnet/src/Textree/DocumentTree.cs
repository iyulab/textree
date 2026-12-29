using System.Globalization;
using System.Text.Json.Nodes;

namespace Textree;

/// <summary>Why the engine did not do what was asked.</summary>
/// <param name="Kind"><c>usage</c> (the request is wrong), <c>refused</c> (it would break an
/// invariant, or a plan is not what its operations give), <c>stale</c> (the folder changed since
/// the plan or the page was made) or <c>failed</c> (writing failed and was undone).</param>
/// <param name="Message">The lines the command line prints for the same input.</param>
public sealed record EngineError(string Kind, string Message);

/// <summary>The outcome of one call: a result or an error.</summary>
public sealed record EngineResult(JsonNode? Value, EngineError? Error)
{
    /// <summary>Whether the call gave a result.</summary>
    public bool Ok => Error is null;
}

/// <summary>
/// A hierarchy of Markdown documents, seen through the Textree engine: <see cref="Folder"/> is one on disk,
/// <see cref="StoredTree"/> one read from a store of your own. Nothing is written except by <see cref="ApplyAsync"/>.
/// </summary>
public abstract class DocumentTree
{
    private protected DocumentTree()
    {
    }

    /// <summary>Names this hierarchy: two with the same key are the same documents.</summary>
    public abstract string Key { get; }

    /// <summary>The relation graph: documents, links, tags, backlinks, broken links, orphans.</summary>
    public EngineResult Graph() => Call("graph", null);

    /// <summary>The links that do not resolve.</summary>
    public EngineResult Check() => Call("check", null);

    /// <summary>
    /// The folder and document hierarchy, from <paramref name="path"/> (default: the root). Folders deeper than
    /// <paramref name="depth"/> levels, or that do not fit in <paramref name="maxTokens"/>, are folded to a count.
    /// </summary>
    public EngineResult Tree(string? path = null, long? depth = null, long? skip = null, long? maxTokens = null) =>
        Call("tree", new JsonObject { ["path"] = path, ["depth"] = depth, ["skip"] = skip, ["max_tokens"] = maxTokens });

    /// <summary>The sections that use the words of <paramref name="query"/>, best first, as many as fit.</summary>
    public EngineResult Find(string query, long maxTokens, string? path = null, string? tag = null, long? skip = null) =>
        Call("find", new JsonObject { ["query"] = query, ["path"] = path, ["tag"] = tag, ["skip"] = skip, ["max_tokens"] = maxTokens });

    /// <summary>
    /// A page of a document, of the section under a heading, or of the section a line is in;
    /// <paramref name="next"/> is what the page before gave to read on.
    /// </summary>
    public EngineResult Read(string path, long maxTokens, string? section = null, long? line = null, string? next = null) =>
        Call("read", new JsonObject { ["path"] = path, ["section"] = section, ["line"] = line, ["next"] = next, ["max_tokens"] = maxTokens });

    /// <summary>The documents related to one, closest first, each with why.</summary>
    public EngineResult Related(string path, long maxTokens, string? section = null, long? skip = null) =>
        Call("related", new JsonObject { ["path"] = path, ["section"] = section, ["skip"] = skip, ["max_tokens"] = maxTokens });

    /// <summary>The links that do not resolve, as many as fit.</summary>
    public EngineResult Broken(long maxTokens, string? path = null, long? skip = null) =>
        Call("broken", new JsonObject { ["path"] = path, ["skip"] = skip, ["max_tokens"] = maxTokens });

    /// <summary>What the hierarchy already holds about a new text: the material for deciding where it goes.</summary>
    public EngineResult Prepare(string text, long maxTokens) =>
        Call("prepare", new JsonObject { ["text"] = text, ["max_tokens"] = maxTokens });

    /// <summary>
    /// Holds a text against a plan that files it: <c>missing</c>, its sentences (or with <c>clause</c> that part of one, with <c>instead</c> the written sentence that may say it in other words) that the plan does not write and no document
    /// has; <c>added</c>, the sentences the plan writes that the text does not have; <c>gone</c>, those of the folder that
    /// nothing written takes up, when there are any; <c>altered</c>, lines of the folder that change in a word or a sign though the
    /// text says nothing of it, when there are any; <c>again</c>, what is written into a document that
    /// has a line saying so already, when there is any; <c>unlinked</c>, the documents it names
    /// that the plan neither writes to nor links, when there are any; <c>new_folders</c>, the folders it makes, when there are any; <c>placed</c>, where each sentence, or most of it, went, with
    /// its line once the plan is applied, and no document when that cannot be told. Words are compared, not meaning.
    /// </summary>
    public EngineResult Compare(JsonNode plan, string source, long maxTokens) =>
        Call("compare", new JsonObject { ["plan"] = plan.DeepClone(), ["source"] = source, ["max_tokens"] = maxTokens });

    /// <summary>
    /// What is wide, deep, long or said more than once, largest first, as many as fit. The limits are yours: each leaves
    /// out what is not above it, and without one everything is listed.
    /// </summary>
    /// <param name="maxTokens">Estimated tokens the answer may take.</param>
    /// <param name="path">Only this folder and what is under it.</param>
    /// <param name="measure">Only <c>wide</c>, <c>deep</c>, <c>long</c> or <c>repeated</c>.</param>
    /// <param name="overChildren">Documents and folders directly in a folder.</param>
    /// <param name="overDepth">Pieces of a document's path.</param>
    /// <param name="overChars">Characters of a document.</param>
    /// <param name="overRepeated">Characters that are there again.</param>
    /// <param name="skip">Leave out this many of the largest; needs <paramref name="measure"/>.</param>
    public EngineResult Review(long maxTokens, string? path = null, string? measure = null, long? overChildren = null,
        long? overDepth = null, long? overChars = null, long? overRepeated = null, long? skip = null) =>
        Call("review", new JsonObject
        {
            ["path"] = path, ["measure"] = measure, ["over_children"] = overChildren, ["over_depth"] = overDepth,
            ["over_chars"] = overChars, ["over_repeated"] = overRepeated, ["skip"] = skip, ["max_tokens"] = maxTokens,
        });

    /// <summary>A document's text, headings, tags, links and the links that come to it.</summary>
    public EngineResult ReadDocument(string path) => Call("read_document", new JsonObject { ["path"] = path });

    /// <summary>Every readable document with its text and headings, in one call.</summary>
    public EngineResult Documents() => Call("documents", null);

    /// <summary>
    /// Documents and folders to leave as they are: text someone has settled, say, or a part that others look after. A
    /// change that would write, move, split, merge or delete one, or something in one, or put something new in one, is
    /// refused — when it is planned, and again when it is applied, so what was marked in between is kept too. Links in
    /// them still follow what other changes move. Names are compared without regard to case; a path that names nothing
    /// is not an error. None by default.
    /// </summary>
    public IReadOnlyList<string> Keep { get; set; } = [];

    /// <summary>
    /// The most nodes one change may touch: what it names and the documents it writes. A larger one is refused — when it
    /// is planned, and again when it is applied. No limit by default.
    /// </summary>
    public long? MaxTouched { get; set; }

    /// <summary>The most bytes of link text one change may rewrite, held to like <see cref="MaxTouched"/>.</summary>
    public long? MaxBytes { get; set; }

    /// <summary>
    /// Plans several operations that write the text of documents (add, replace, append,
    /// edit_section — each on a different document) as one change. Writes nothing.
    /// </summary>
    public EngineResult PlanMany(JsonArray operations, JsonNode? policy = null) =>
        Call("plan", new JsonObject { ["operations"] = operations.DeepClone(), ["policy"] = Held(policy) });

    /// <summary>Plans an operation (<c>{"op": "move", ...}</c>). Writes nothing.</summary>
    public EngineResult Plan(JsonNode operation, JsonNode? policy = null) =>
        Call("plan", new JsonObject { ["operation"] = operation.DeepClone(), ["policy"] = Held(policy) });

    /// <summary>
    /// Where links from outside these documents — kept in another place, or published — have to point once a plan is
    /// written: <c>{"links": [{"link", "fate", "to"}]}</c> in the order given, where <c>fate</c> is <c>same</c>,
    /// <c>moved</c>, <c>heading_gone</c>, <c>gone</c> or <c>unknown</c> (it named nothing before either). Ask before the plan is
    /// applied. Writes nothing.
    /// </summary>
    /// <param name="plan">A plan made for the documents as they are.</param>
    /// <param name="links">What the links name: <c>{"path": "a.md", "heading": "day-1"}</c>; <c>heading</c> is the heading's text
    /// or its anchor and may be left out.</param>
    public EngineResult Follow(JsonNode plan, JsonArray links) =>
        Call("follow", new JsonObject { ["plan"] = plan.DeepClone(), ["links"] = links.DeepClone() });

    /// <summary>
    /// A plan for a reader with little room: the plan itself when it fits, else what it does to which document, without
    /// the texts and the documents it read; <c>left_out</c> then says what is missing. A shortened plan cannot be applied.
    /// </summary>
    public static EngineResult ShowPlan(JsonNode plan, long maxTokens) =>
        Send($"{{\"op\":\"show_plan\",\"args\":{new JsonObject { ["plan"] = plan.DeepClone(), ["max_tokens"] = maxTokens }.ToJsonString()}}}");

    /// <summary>
    /// Writes a plan, only if nothing it read has changed and it is exactly what its operations
    /// give on the documents now.
    /// </summary>
    public abstract ValueTask<EngineResult> ApplyAsync(JsonNode plan, CancellationToken cancellationToken = default);

    /// <summary>The part of a request that says where the documents are, as JSON: <c>"root":…</c> or <c>"snapshot":…</c>.</summary>
    private protected abstract string Place { get; }

    /// <summary>Has the engine check a plan that is to be applied.</summary>
    private protected EngineResult CallApply(JsonNode plan) =>
        Call("apply", new JsonObject { ["plan"] = plan.DeepClone(), ["keep"] = KeepJson(), ["max_touched"] = MaxTouched, ["max_bytes"] = MaxBytes });

    /// <summary>The policy with <see cref="Keep"/> added to what it keeps itself, and the lower of its limits and these.</summary>
    private JsonNode? Held(JsonNode? policy)
    {
        var copy = policy?.DeepClone();
        if (copy is not (null or JsonObject))
        {
            return copy;
        }
        var all = copy as JsonObject ?? [];
        Limit(all, "max_touched", MaxTouched);
        Limit(all, "max_bytes", MaxBytes);
        if (Keep.Count == 0)
        {
            return all;
        }
        if (all["keep"] is not { } own)
        {
            all["keep"] = KeepJson();
        }
        else if (own is JsonArray list)
        {
            foreach (var path in Keep)
            {
                list.Add((JsonNode?)path);
            }
        }
        return all;
    }

    private static void Limit(JsonObject policy, string name, long? limit)
    {
        // A limit of its own that is not a number is left for the engine to turn down.
        if (limit is { } most && (policy[name] is null || (long.TryParse(policy[name]!.ToJsonString(), NumberStyles.None, CultureInfo.InvariantCulture, out var own) && own > most)))
        {
            policy[name] = most;
        }
    }

    private JsonArray KeepJson() => new([.. Keep.Select(path => (JsonNode?)path)]);

    private protected EngineResult Call(string op, JsonObject? args) =>
        Send($"{{\"op\":\"{op}\",{Place},\"args\":{(args ?? new JsonObject()).ToJsonString()}}}");

    private static EngineResult Send(string request)
    {
        var response = JsonNode.Parse(Native.Call(request))!;
        if (response["ok"]?.GetValue<bool>() == true)
        {
            return new EngineResult(response["result"]?.DeepClone(), null);
        }
        var error = response["error"]!;
        return new EngineResult(null, new EngineError(
            error["kind"]?.GetValue<string>() ?? "failed",
            error["message"]?.GetValue<string>() ?? ""));
    }
}
