using Xunit;

namespace Textree.Ingest.Tests;

/// <summary>Ingest with <see cref="IngestOptions.Rewrite"/>: the model words the lines, the code sees to the rest.</summary>
public sealed class RewritingTests
{
    private const string Watering = "# Watering\n\nIn the morning.  \n\n## Schedule\n\n- May: every two days.\n- June: every day.\n\n#garden\n";

    private static Scratch Garden() => new Scratch()
        .File("garden/garden.md", "# Garden\n\nThe beds.\n\n- [Watering](watering.md)\n- [Pump Care](pump-care.md)\n")
        .File("garden/watering.md", Watering)
        .File("garden/pump-care.md", "# Pump Care\n\nOil the pump every spring.\n")
        .File("reading/books.md", "# Books\n\n- A book about soil.\n");

    private const string Note = "drip lines on the back bed now, watering only if it has not rained\nwent by Pump Care, oiled it\nhungry lol\n";

    private static readonly IngestOptions Rewrite = new() { Rewrite = true };

    private static CancellationToken Ct => TestContext.Current.CancellationToken;

    private static bool Sorts(string prompt) => prompt.Contains("Decide which lines of it go into which document");

    private static bool Writes(string prompt) => prompt.Contains("You add what a note tells");

    /// <summary>The number a prompt gives a document that is shown in it: D3 for <c>D3. garden/watering.md</c>.</summary>
    private static string Shown(string prompt, string path) =>
        prompt.Split('\n').First(l => l.Contains(path) && l.StartsWith('D')).Split('.')[0];

    private static ScriptedChat Chat(string written) => new((prompt, _) =>
        Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1, 2, 3], "document": "{{Shown(prompt, "garden/watering.md")}}"}]}"""
        : Writes(prompt) ? written.Replace("PUMP", prompt.Split('\n').First(l => l.Contains(": [[pump-care")).Split('.')[0])
        : throw new InvalidOperationException(prompt));

    private const string Good = """
        {"write": [
          {"to": "T1", "from": [1], "text": "- The back bed has drip lines; water it only when it has not rained.", "after": 7},
          {"to": "T1", "from": [2], "text": "- The pump was oiled as Pump Care says.", "after": null}],
         "already": [], "left_out": [{"line": 3, "words": "hungry lol", "why": "small talk"}],
         "links": [{"link": "PUMP", "line": 2, "sends": true}]}
        """;

    [Fact]
    public async Task Writes_new_lines_between_the_old_ones_and_says_what_it_left_out()
    {
        using var s = Garden();
        var result = await new Ingester(new Folder(s.Root), Chat(Good)).IngestAsync(new IngestRequest(Note), Rewrite, Ct);
        Assert.Equal("planned", result.Outcome);
        Assert.Equal(("small talk", 3), (Assert.Single(result.Dropped!).Why, result.Dropped![0].Line));
        Assert.Empty(result.Verbatim!);
        Assert.NotNull(result.Compared);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Equal(
            "# Watering\n\nIn the morning.  \n\n## Schedule\n\n- May: every two days.\n- The back bed has drip lines; water it only when it has not rained.\n"
            + "- June: every day.\n- The pump was oiled as [[pump-care|Pump Care]] says.\n\n#garden\n",
            s.Read("garden/watering.md"));
    }

    [Fact]
    public async Task Names_that_are_only_words_get_no_link()
    {
        using var s = Garden();
        var chat = Chat(Good.Replace("\"sends\": true", "\"sends\": false").Replace("as Pump Care says", "as [[pump-care|Pump Care]] says"));
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest(Note), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("- The pump was oiled as Pump Care says.\n", s.Read("garden/watering.md"));
    }

    [Fact]
    public async Task A_link_that_was_not_shown_is_written_as_words()
    {
        using var s = Garden();
        var chat = Chat(Good.Replace("The back bed has", "The [[secret|back bed]] has").Replace("not rained.\"", "not rained, see [books](../reading/books.md).\""));
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest(Note), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("- The back bed has drip lines; water it only when it has not rained, see books.\n", s.Read("garden/watering.md"));
    }

    [Theory]
    [InlineData("no answer at all")]
    [InlineData("""{"write": [], "already": [], "left_out": []}""")]
    public async Task What_the_model_does_not_word_goes_in_as_it_is_and_is_said(string answer)
    {
        using var s = Garden();
        var result = await new Ingester(new Folder(s.Root), Chat(answer)).IngestAsync(new IngestRequest(Note), Rewrite, Ct);
        Assert.Equal("planned", result.Outcome);
        Assert.Equal([1, 2, 3], Assert.Single(result.Verbatim!).Lines);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("- drip lines on the back bed now, watering only if it has not rained\n", s.Read("garden/watering.md"));
    }

    [Fact]
    public async Task What_is_missing_is_asked_for_again()
    {
        using var s = Garden();
        var chat = Chat(Good.Replace("; water it only when it has not rained", ""));
        await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest(Note), Rewrite, Ct);
        Assert.Contains(chat.Prompts, p => p.Contains("Your last answer:") && p.Contains("seems to be missing: \"only if it has not rained\""));
    }

    [Fact]
    public async Task A_text_that_is_a_document_goes_in_word_for_word()
    {
        using var s = Garden();
        const string text = "# Drip lines\n\nDrip lines use half the water.\n";
        var chat = new ScriptedChat((prompt, _) => ScriptedChat.AsksWhere(prompt)
            ? (prompt.Contains("You are in: the top folder") ? """{"choice":"garden"}""" : """{"choice":"here"}""")
            : """{"action":"new_document","name":"drip-lines","title":"Drip lines"}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest(text), Rewrite, Ct);
        Assert.Equal("planned", result.Outcome);
        Assert.Empty(result.Verbatim!);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("Drip lines use half the water.", s.Read("garden/drip-lines.md"));
        Assert.DoesNotContain(chat.Prompts, Writes);
    }

    [Fact]
    public async Task Small_talk_alone_is_nothing_to_file()
    {
        using var s = Garden();
        var chat = new ScriptedChat((_, _) => """{"finished": false, "parts": [{"about": "a greeting", "lines": [1], "document": "talk"}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest("hi all, happy friday"), Rewrite, Ct);
        Assert.Equal(("empty", "a greeting"), (result.Outcome, Assert.Single(result.Dropped!).Why));
    }

    [Fact]
    public async Task Without_the_option_nothing_of_it_is_asked_or_answered()
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => ScriptedChat.AsksWhere(prompt)
            ? (prompt.Contains("You are in: the top folder") ? """{"choice":"garden"}""" : """{"choice":"here"}""")
            : """{"action":"append","item":"D2","heading":"Drip"}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest("Drip lines use half the water."), null, Ct);
        Assert.Null(result.Dropped);
        Assert.Null(result.Compared);
        Assert.DoesNotContain(chat.Prompts, p => Sorts(p) || Writes(p));
    }

    [Theory]
    // An item takes the mark of the list; a numbered one the next number, at the end of its list.
    [InlineData("# A\n\n* one\n* two\n", 3, "- new", "# A\n\n* one\n* new\n* two\n")]
    [InlineData("# A\n\n1. one\n2. two\n\nMore.\n", 3, "1. new", "# A\n\n1. one\n2. two\n3. new\n\nMore.\n")]
    [InlineData("# A\n\n1. one\n2. two\n\n#t\n", null, "3. new", "# A\n\n1. one\n2. two\n3. new\n\n#t\n")]
    // A row goes under a row, a sentence is a paragraph.
    [InlineData("# A\n\n| x |\n|---|\n| 1 |\n\nEnd.\n", 5, "| 2 |", "# A\n\n| x |\n|---|\n| 1 |\n| 2 |\n\nEnd.\n")]
    [InlineData("# A\n\nOne and\nstill one.\n\nTwo.\n", 3, "New.", "# A\n\nOne and\nstill one.\n\nNew.\n\nTwo.\n")]
    // What is there stays byte for byte: line ends, blanks at the end of a line, no last line break.
    [InlineData("# A\r\n\r\n- one  \r\n- two", 3, "- new", "# A\r\n\r\n- one  \r\n- new\r\n- two")]
    public void A_new_line_goes_where_it_belongs_and_the_old_ones_stay(string document, int? after, string text, string expected) =>
        Assert.Equal(expected, Writing.Insert(document, [new NewLine(text, after)]));
}
