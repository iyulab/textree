using System.Text.Json.Nodes;
using System.Text.Json.Serialization;

namespace Textree.Ingest;

/// <summary>New text to place.</summary>
/// <param name="Text">The Markdown text.</param>
/// <param name="Title">A title for it, if it has one that is not in the text.</param>
/// <param name="Source">Where it came from (kept out of the text; for the consumer's records).</param>
public sealed record IngestRequest(string Text, string? Title = null, string? Source = null);

/// <summary>How to ingest.</summary>
/// <param name="MaxRepairs">How many times a refused plan is made again before giving up.</param>
/// <param name="MaxDepth">How many folders deep the walk goes at most.</param>
/// <param name="Rewrite">Put a note in haste, a chat or minutes in piece by piece, each line where it belongs and in the text's own words,
/// instead of as one block. A line is worded anew only when the text is in another language than the documents. A text that already
/// reads like a document goes in as it is. Off by default.</param>
public sealed record IngestOptions(int MaxRepairs = 3, int MaxDepth = 8, bool Rewrite = false);

/// <summary>Where one piece of the text goes.</summary>
/// <param name="Piece">The piece, numbered from 1 in the order of the text.</param>
/// <param name="Form"><c>append_section</c>, <c>add_to_section</c>, <c>add_document</c> or <c>add_folder</c>.</param>
/// <param name="Target">The document written (for a new folder: its own document).</param>
/// <param name="Heading">The section heading it goes under, when there is one.</param>
public sealed record Placement(
    [property: JsonPropertyName("piece")] int Piece,
    [property: JsonPropertyName("form")] string Form,
    [property: JsonPropertyName("target")] string Target,
    [property: JsonPropertyName("heading"), JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] string? Heading);

/// <summary>The outcome of an ingest.</summary>
public sealed class IngestResult
{
    /// <summary><c>planned</c> (a checked plan), <c>empty</c> (everything is already there) or <c>failed</c>.</summary>
    [JsonPropertyName("outcome")] public required string Outcome { get; init; }

    /// <summary>Where each piece of the text goes.</summary>
    [JsonPropertyName("placement")] public IReadOnlyList<Placement> Placement { get; init; } = [];

    /// <summary>The plan, for apply_plan — present when the outcome is <c>planned</c>.</summary>
    [JsonPropertyName("plan"), JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public JsonNode? Plan { get; init; }

    /// <summary>Why it failed: the last refusal's lines, each led by the operation that ran into it
    /// (<c>add_document: refused [I5] con.md: …</c>), or what went wrong.</summary>
    [JsonPropertyName("violations"), JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public IReadOnlyList<string>? Violations { get; init; }

    /// <summary>With <see cref="IngestOptions.Rewrite"/>: the text held against the plan, as <see cref="DocumentTree.Compare"/> gives it.</summary>
    [JsonPropertyName("compared"), JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public JsonNode? Compared { get; init; }

    /// <summary>With <see cref="IngestOptions.Rewrite"/>: what was left out on purpose.</summary>
    [JsonPropertyName("dropped"), JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public IReadOnlyList<Dropped>? Dropped { get; init; }

    /// <summary>With <see cref="IngestOptions.Rewrite"/>: lines that were not written because the folder says it already.</summary>
    [JsonPropertyName("already"), JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public IReadOnlyList<AlreadyThere>? Already { get; init; }

    /// <summary>With <see cref="IngestOptions.Rewrite"/>: lines put in word for word, because the model gave them no place or its version could not be used.</summary>
    [JsonPropertyName("verbatim"), JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public IReadOnlyList<Verbatim>? Verbatim { get; init; }

    /// <summary>With <see cref="IngestOptions.Rewrite"/>: lines of the folder that a new line may no longer agree with. They are left as they are.</summary>
    [JsonPropertyName("stands_beside"), JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public IReadOnlyList<StandsBeside>? StandsBeside { get; init; }

    /// <summary>How it was decided — kept for evaluation, not part of a tool's answer.</summary>
    [JsonIgnore] public IngestTrace Trace { get; init; } = new();
}

/// <summary>Something of the text that was left out on purpose.</summary>
/// <param name="Line">The line of the text it is in, from 1.</param>
/// <param name="Text">What was left out, in the text's words.</param>
/// <param name="Why">The model's reason.</param>
public sealed record Dropped(
    [property: JsonPropertyName("line")] int Line,
    [property: JsonPropertyName("text")] string Text,
    [property: JsonPropertyName("why")] string Why);

/// <summary>A line of the text that a document says already.</summary>
/// <param name="Line">The line of the text, from 1.</param>
/// <param name="Text">That line.</param>
/// <param name="Path">The document.</param>
/// <param name="There">The document's line.</param>
public sealed record AlreadyThere(
    [property: JsonPropertyName("line")] int Line,
    [property: JsonPropertyName("text")] string Text,
    [property: JsonPropertyName("path")] string Path,
    [property: JsonPropertyName("there")] string There);

/// <summary>Lines of the text that were put in word for word.</summary>
/// <param name="Lines">The lines of the text, from 1.</param>
/// <param name="Path">The document they are in.</param>
/// <param name="Why">Why no rewritten line stands for them.</param>
public sealed record Verbatim(
    [property: JsonPropertyName("lines")] IReadOnlyList<int> Lines,
    [property: JsonPropertyName("path")] string Path,
    [property: JsonPropertyName("why")] string Why);

/// <summary>A line of the folder left as it is though a new one may say otherwise.</summary>
/// <param name="Path">The document.</param>
/// <param name="Text">The line that is left.</param>
/// <param name="New">The new line.</param>
public sealed record StandsBeside(
    [property: JsonPropertyName("path")] string Path,
    [property: JsonPropertyName("text")] string Text,
    [property: JsonPropertyName("new")] string New);

/// <summary>What the harness did: each model call and each step of the walk.</summary>
public sealed class IngestTrace
{
    /// <summary>The decisions, in the order they were made.</summary>
    public List<TraceStep> Steps { get; } = [];
    /// <summary>How many times the model was called.</summary>
    public int ModelCalls { get; set; }
    /// <summary>Tokens sent, as the model reported them.</summary>
    public long InputTokens { get; set; }
    /// <summary>Tokens received, as the model reported them.</summary>
    public long OutputTokens { get; set; }
    /// <summary>How many times a refused plan was made again.</summary>
    public int Repairs { get; set; }
    /// <summary>Model answers refused because they named something they were not shown.</summary>
    public int UnseenCitations { get; set; }
    /// <summary>Folder decisions where the first two answers disagreed and a third was asked.</summary>
    public int Disagreements { get; set; }
    /// <summary>How long the ingest took.</summary>
    public TimeSpan Elapsed { get; set; }
}

/// <summary>One decision: where the walk was, what was shown, what the model answered.</summary>
public sealed record TraceStep(int Piece, string At, IReadOnlyList<string> Shown, string Answer, string? Refusal);
