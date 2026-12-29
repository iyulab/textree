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

    private static string Pump(string prompt) => (prompt.Split('\n').FirstOrDefault(l => l.StartsWith('K') && l.Contains("\"Pump Care\"", StringComparison.OrdinalIgnoreCase)) ?? "K0.").Split('.')[0];

    private static bool Checks(string prompt) => prompt.Contains("Check each of them against the note");

    private static bool Calls(string prompt) => prompt.Contains("whether the note means the document");

    private static ScriptedChat Chat(string written, string faults = "", string pump = "document", string change = "{}") => new((prompt, _) =>
        Calls(prompt) ? $$"""{"names": [{"name": "{{Pump(prompt)}}", "is": "{{pump}}"}]}"""
        : Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1, 2, 3], "document": "{{Shown(prompt, "garden/watering.md")}}"}]}"""
        : Checks(prompt) ? $$"""{"faults": [{{faults}}]}"""
        : prompt.Contains("You have answered") ? change
        : Writes(prompt) ? written
        : throw new InvalidOperationException(prompt));

    private const string Good = """
        {"write": [
          {"to": "T1", "from": [1], "text": "- The back bed has drip lines; water it only when it has not rained.", "after": 7},
          {"to": "T1", "from": [2], "text": "- The pump was oiled as Pump Care says.", "after": null}],
         "already": [], "left_out": [{"line": 3, "words": "hungry lol", "why": "small talk"}]}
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
        var chat = Chat(Good.Replace("as Pump Care says", "as [[pump-care|Pump Care]] says"), pump: "thing");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest(Note.Replace("Pump Care", "pump care")), Rewrite, Ct);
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
        Assert.Contains(chat.Prompts, p => p.Contains("You have answered") && p.Contains("seems to be missing: \"only if it has not rained\""));
    }

    [Fact]
    public async Task What_is_still_missing_at_the_end_is_told()
    {
        using var s = Garden();
        var chat = Chat(Good.Replace("; water it only when it has not rained", ""));
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest(Note), Rewrite, Ct);
        Assert.Contains(result.Dropped!, d => d.Line == 1 && d.Text.EndsWith("only if it has not rained"));
    }

    [Fact]
    public async Task A_correction_gives_only_what_changes()
    {
        using var s = Garden();
        var chat = Chat(Good.Replace("; water it only when it has not rained", ""),
            change: """{"change": [{"line": "W1", "text": "- The back bed has drip lines; water it only if it has not rained."}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest(Note), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("- June: every day.\n- The pump was oiled as [[pump-care|Pump Care]] says.\n", s.Read("garden/watering.md"));
        Assert.Contains("- The back bed has drip lines; water it only if it has not rained.\n", s.Read("garden/watering.md"));
        Assert.Single(result.Dropped!);
    }

    [Theory]
    // A date of another line, and a plan told as done: asked for again, then the note's own line.
    [InlineData("closed on 7 May\noiled the pump twice\n", "- 7 May: oiled the pump twice.", "- oiled the pump twice\n")]
    [InlineData("Watering 창고는 닫혀 있음\n태엽 스무 개 미리 산다\n", "- 태엽 스무 개를 미리 샀다.", "- 태엽 스무 개 미리 산다\n")]
    public async Task What_still_says_more_than_the_note_gives_way_to_the_note(string note, string written, string expected)
    {
        using var s = Garden();
        var first = note.Split('\n')[0];
        var chat = Chat($$"""{"write": [{"to": "T1", "from": [1], "text": "- {{first}}"}, {"to": "T1", "from": [2], "text": "{{written}}"}], "already": [], "left_out": []}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest(note), Rewrite, Ct);
        Assert.Contains(chat.Prompts, p => p.Contains("You have answered") && p.Contains("W2 "));
        Assert.Equal([2], Assert.Single(result.Verbatim!).Lines);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains(expected, s.Read("garden/watering.md"));
        Assert.DoesNotContain(written, s.Read("garden/watering.md"));
    }

    [Fact]
    public async Task What_the_check_finds_is_asked_for_again()
    {
        using var s = Garden();
        var chat = Chat(Good, """{"line": "W2", "wrong": "The pump was oiled", "right": "went by Pump Care"}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest(Note), Rewrite, Ct);
        Assert.Contains(chat.Prompts, p => p.Contains("You have answered") && p.Contains("W2 says \"The pump was oiled\", and the note says"));
        Assert.Empty(result.Verbatim!);
    }

    [Fact]
    public async Task A_line_that_follows_a_document_is_not_put_into_it()
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Calls(prompt) ? $$"""{"names": [{"name": "{{Pump(prompt)}}", "is": "document"}]}"""
            : Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1, 3], "document": "{{Shown(prompt, "garden/watering.md")}}"}, {"about": "pump", "lines": [2], "document": "{{Shown(prompt, "garden/pump-care.md")}}"}]}"""
            : Checks(prompt) ? """{"faults": []}""" : Good);
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest(Note), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("[[pump-care|Pump Care]]", s.Read("garden/watering.md"));
    }

    [Theory]
    [InlineData("- May | 3 mm", "| May | 3 mm |")]
    [InlineData("- May | 3 mm | dry", "- May: 3 mm, dry")]
    public async Task Cells_become_a_row_only_where_they_fill_the_columns(string given, string expected)
    {
        using var s = Garden().File("garden/watering.md", "# Watering\n\n| Month | Rain |\n|---|---|\n| April | 9 mm |\n\nEnd.\n");
        var result = await new Ingester(new Folder(s.Root), Chat(Good.Replace("- The back bed has drip lines; water it only when it has not rained.", given))).IngestAsync(new IngestRequest(Note.Replace("drip lines on the back bed now, watering only if it has not rained", "watering in May 3 mm, dry")), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains(expected + "\n", s.Read("garden/watering.md"));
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
    // What is under an item stays under it.
    [InlineData("# A\n\n- one\n  - part\n  - more\n- two\n", 3, "- new", "# A\n\n- one\n  - part\n  - more\n- new\n- two\n")]
    // A row goes under a row, a sentence is a paragraph.
    [InlineData("# A\n\n| x |\n|---|\n| 1 |\n\nEnd.\n", 5, "| 2 |", "# A\n\n| x |\n|---|\n| 1 |\n| 2 |\n\nEnd.\n")]
    [InlineData("# A\n\nOne and\nstill one.\n\nTwo.\n", 3, "New.", "# A\n\nOne and\nstill one.\n\nNew.\n\nTwo.\n")]
    // What is there stays byte for byte: line ends, blanks at the end of a line, no last line break.
    [InlineData("# A\r\n\r\n- one  \r\n- two", 3, "- new", "# A\r\n\r\n- one  \r\n- new\r\n- two")]
    public void A_new_line_goes_where_it_belongs_and_the_old_ones_stay(string document, int? after, string text, string expected) =>
        Assert.Equal(expected, Writing.Insert(document, [new NewLine(text, after)]));
}
