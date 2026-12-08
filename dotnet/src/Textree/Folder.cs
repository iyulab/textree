using System.Runtime.InteropServices;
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
/// A folder of Markdown documents, seen through the Textree engine. Every method reads the folder
/// as it is at the time of the call. Nothing is written except by <see cref="Apply"/>.
/// </summary>
public sealed class Folder
{
    /// <summary>Opens a folder. Nothing is read until a method is called.</summary>
    /// <param name="root">The folder that holds the documents.</param>
    public Folder(string root) => Root = root;

    /// <summary>The folder.</summary>
    public string Root { get; }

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

    /// <summary>What the folder already holds about a new text: the material for deciding where it goes.</summary>
    public EngineResult Prepare(string text, long maxTokens) =>
        Call("prepare", new JsonObject { ["text"] = text, ["max_tokens"] = maxTokens });

    /// <summary>A document's text, headings, tags, links and the links that come to it.</summary>
    public EngineResult ReadDocument(string path) => Call("read_document", new JsonObject { ["path"] = path });

    /// <summary>Every readable document with its text and headings, in one call.</summary>
    public EngineResult Documents() => Call("documents", null);

    /// <summary>
    /// Plans several operations that write the text of documents (add, replace, append,
    /// edit_section — each on a different document) as one change. Writes nothing.
    /// </summary>
    public EngineResult PlanMany(JsonArray operations, JsonNode? policy = null) =>
        Call("plan", new JsonObject { ["operations"] = operations.DeepClone(), ["policy"] = policy?.DeepClone() });

    /// <summary>Plans an operation (<c>{"op": "move", ...}</c>). Writes nothing.</summary>
    public EngineResult Plan(JsonNode operation, JsonNode? policy = null) =>
        Call("plan", new JsonObject { ["operation"] = operation.DeepClone(), ["policy"] = policy?.DeepClone() });

    /// <summary>
    /// Writes a plan, only if nothing it read has changed and it is exactly what its operations
    /// give on the folder now.
    /// </summary>
    public EngineResult Apply(JsonNode plan) => Call("apply", new JsonObject { ["plan"] = plan.DeepClone() });

    private EngineResult Call(string op, JsonObject? args)
    {
        var request = new JsonObject { ["op"] = op, ["root"] = Root, ["args"] = args ?? new JsonObject() };
        var response = JsonNode.Parse(Native.Call(request.ToJsonString()))!;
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

internal static partial class Native
{
    private const string Library = "textree_ffi";

    [LibraryImport(Library, EntryPoint = "textree_call")]
    private static partial IntPtr TextreeCall(IntPtr request);

    [LibraryImport(Library, EntryPoint = "textree_free")]
    private static partial void TextreeFree(IntPtr response);

    public static string Call(string request)
    {
        var input = Marshal.StringToCoTaskMemUTF8(request);
        try
        {
            var output = TextreeCall(input);
            if (output == IntPtr.Zero)
            {
                return """{"ok":false,"error":{"kind":"failed","message":"error: no response\n"}}""";
            }
            try
            {
                return Marshal.PtrToStringUTF8(output) ?? "";
            }
            finally
            {
                TextreeFree(output);
            }
        }
        finally
        {
            Marshal.FreeCoTaskMem(input);
        }
    }
}
