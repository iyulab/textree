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

    private static bool Writes(string prompt) => (prompt.Contains("You say which pieces make a new line") || prompt.Contains("You add what a note tells"));

    /// <summary>The number a prompt gives a document that is shown in it: D3 for <c>D3. garden/watering.md</c>.</summary>
    private static string Shown(string prompt, string path) =>
        prompt.Split('\n').First(l => l.Contains(path) && l.StartsWith('D')).Split('.')[0];

    private static string Pump(string prompt) => (prompt.Split('\n').FirstOrDefault(l => l.StartsWith('K') && l.Contains("\"Pump Care\"", StringComparison.OrdinalIgnoreCase)) ?? "K0.").Split('.')[0];

    private static bool Calls(string prompt) => prompt.Contains("whether the note means the document");

    private static ScriptedChat Chat(string written, string pump = "document", string again = """{"lines": []}""", string document = "garden/watering.md") => new((prompt, _) =>
        Calls(prompt) ? $$"""{"names": [{"name": "{{Pump(prompt)}}", "is": "{{pump}}"}]}"""
        : Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1, 2, 3], "document": "{{Shown(prompt, document)}}"}]}"""
        : prompt.Contains("You have answered") || prompt.Contains("You answered") ? again
        : Writes(prompt) ? written
        : throw new InvalidOperationException(prompt));

    private const string Good = """
        {"lines": [
          {"pieces": ["1a"], "about": "Drip lines", "to": "T1", "after": 7},
          {"pieces": ["2a"], "about": "Pump Care", "to": "T1"}],
         "left_out": [{"pieces": ["3a"], "why": "small talk"}]}
        """;

    [Fact]
    public async Task Puts_the_words_of_the_note_between_the_old_lines_and_says_what_it_left_out()
    {
        using var s = Garden();
        var result = await new Ingester(new Folder(s.Root), Chat(Good)).IngestAsync(new IngestRequest(Note), Rewrite, Ct);
        Assert.Equal("planned", result.Outcome);
        Assert.Equal(("small talk", 3), (Assert.Single(result.Dropped!).Why, result.Dropped![0].Line));
        Assert.Empty(result.Verbatim!);
        Assert.NotNull(result.Compared);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Equal(
            "# Watering\n\nIn the morning.  \n\n## Schedule\n\n- May: every two days.\n- Drip lines on the back bed now, watering only if it has not rained\n"
            + "- June: every day.\n- Went by [[pump-care|Pump Care]], oiled it\n\n#garden\n",
            s.Read("garden/watering.md"));
    }

    [Fact]
    public async Task What_a_line_is_about_stands_in_front_of_it()
    {
        using var s = Garden();
        var chat = Chat("""{"lines": [{"pieces": ["1a"], "to": "T1"}, {"pieces": ["2a"], "about": "Back bed", "to": "T1"}, {"pieces": ["3a"], "about": "The harbour", "to": "T1"}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest("drip lines on the back bed\nleave them off till friday\nwent well\n"), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        // A name that neither the note nor the folder has is not put in.
        Assert.Contains("- Back bed: Leave them off till friday\n- Went well\n", s.Read("garden/watering.md"));
    }

    [Fact]
    public async Task Names_that_are_only_words_get_no_link()
    {
        using var s = Garden();
        var result = await new Ingester(new Folder(s.Root), Chat(Good, pump: "thing")).IngestAsync(new IngestRequest(Note.Replace("Pump Care", "pump care")), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("- Went by pump care, oiled it\n", s.Read("garden/watering.md"));
    }

    [Fact]
    public async Task A_link_that_was_not_shown_is_written_as_words()
    {
        using var s = Garden();
        var result = await new Ingester(new Folder(s.Root), Chat(Good)).IngestAsync(new IngestRequest(Note.Replace("back bed", "[[beds/back|back bed]]")), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("- Drip lines on the back bed now,", s.Read("garden/watering.md"));
    }

    [Theory]
    [InlineData("no answer at all")]
    [InlineData("""{"lines": []}""")]
    public async Task What_the_model_does_not_place_goes_in_as_it_is_and_is_said(string answer)
    {
        using var s = Garden();
        var result = await new Ingester(new Folder(s.Root), Chat(answer, again: answer)).IngestAsync(new IngestRequest(Note), Rewrite, Ct);
        Assert.Equal("planned", result.Outcome);
        Assert.Equal([1, 2, 3], Assert.Single(result.Verbatim!).Lines);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("- Drip lines on the back bed now, watering only if it has not rained\n", s.Read("garden/watering.md"));
    }

    [Fact]
    public async Task What_is_in_no_line_or_left_out_though_it_tells_something_is_asked_for_again()
    {
        using var s = Garden();
        var chat = Chat("""{"lines": [{"pieces": ["2a"], "to": "T1"}], "left_out": [{"pieces": ["1a"], "why": "no matter"}, {"pieces": ["3a"], "why": "small talk"}]}""",
            again: """{"lines": [{"pieces": ["1a", "2a"], "to": "T1", "after": 7}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest(Note), Rewrite, Ct);
        Assert.Contains(chat.Prompts, p => p.Contains("You have answered") && p.EndsWith("Leave one out only when it is small talk.\n") && p.Contains("\n1a| drip lines") && !p.Contains("none of them:\n3a"));
        Assert.Equal(3, Assert.Single(result.Dropped!).Line);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("- May: every two days.\n- Drip lines on the back bed now, watering only if it has not rained\n", s.Read("garden/watering.md"));
        // What was placed once is not placed again.
        Assert.Equal(2, s.Read("garden/watering.md").Split("oiled it").Length);
    }

    [Fact]
    public async Task A_line_that_follows_a_document_is_not_put_into_it()
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Calls(prompt) ? $$"""{"names": [{"name": "{{Pump(prompt)}}", "is": "document"}]}"""
            : Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1, 3], "document": "{{Shown(prompt, "garden/watering.md")}}"}, {"about": "pump", "lines": [2], "document": "{{Shown(prompt, "garden/pump-care.md")}}"}]}"""
            : Good);
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest(Note), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("[[pump-care|Pump Care]]", s.Read("garden/watering.md"));
    }

    [Fact]
    public async Task Lines_thrown_together_go_where_they_were_sorted_to()
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Calls(prompt) ? """{"names": []}"""
            : Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1, 3], "document": "{{Shown(prompt, "garden/watering.md")}}"}, {"about": "pump", "lines": [2], "document": "{{Shown(prompt, "garden/pump-care.md")}}"}]}"""
            : """{"lines": [{"pieces": ["1a", "2a", "3a"], "about": "Pump", "to": "T1", "after": 7}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest("water the back bed\nthe pump got its oil\nthe hose is short\n pump care\n"), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("- The pump got its oil\n", s.Read("garden/pump-care.md"));
        Assert.Contains("- May: every two days.\n- Water the back bed\n- The hose is short\n", s.Read("garden/watering.md"));
    }

    [Fact]
    public async Task A_line_of_the_note_is_not_torn_apart()
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1, 2], "document": "{{Shown(prompt, "garden/watering.md")}}"}, {"about": "books", "lines": [2], "document": "{{Shown(prompt, "reading/books.md")}}"}]}"""
            : """{"lines": [{"pieces": ["1b"], "to": "T1", "after": 7}, {"pieces": ["1a"], "to": "T1"}, {"pieces": ["2a"], "to": "T1"}, {"pieces": ["2b"], "to": "T2"}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest("the soil is dry. it gets water on Monday\nthe price of watering cans goes up. the book about soil stays as it is\n"), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("- The soil is dry. It gets water on Monday\n", s.Read("garden/watering.md"));
        Assert.Contains("- The price of watering cans goes up. The book about soil stays as it is\n", s.Read("garden/watering.md"));
        Assert.Contains("- The price of watering cans goes up. The book about soil stays as it is\n", s.Read("reading/books.md"));
    }

    private const string Worded = """
        {"write": [
          {"to": "T1", "from": [1], "text": "- 뒤쪽 화단에 점적 호스를 놓았다. 비가 오지 않았을 때만 물을 준다.", "after": 3}],
         "left_out": [{"line": 2, "words": "oiled it", "why": "딴 일"}, {"line": 3, "why": "잡담"}]}
        """;

    private static Scratch Hangul() => new Scratch().File("garden/watering.md", "# Watering 물 주기\n\n- 오월에는 이틀에 한 번 준다.\n\n아침에 준다.\n");

    [Fact]
    public async Task A_note_in_another_language_is_worded_in_the_folders()
    {
        using var s = Hangul();
        var chat = Chat(Worded);
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest(Note), Rewrite, Ct);
        Assert.DoesNotContain(chat.Prompts, p => p.Contains("You answered"));
        Assert.Equal([2, 3], result.Dropped!.Select(d => d.Line));
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("- 오월에는 이틀에 한 번 준다.\n- 뒤쪽 화단에 점적 호스를 놓았다. 비가 오지 않았을 때만 물을 준다.\n", s.Read("garden/watering.md"));
    }

    [Fact]
    public async Task What_is_in_the_wrong_language_or_missing_is_asked_for_again_and_then_goes_in_as_it_is()
    {
        using var s = Hangul();
        const string bad = """{"write": [{"to": "T1", "from": [1], "text": "- Water the back bed when it has not rained."}], "left_out": [{"line": 3, "why": "잡담"}]}""";
        var chat = Chat(bad, again: Worded.Replace("""{"line": 2, "words": "oiled it", "why": "딴 일"}, """, ""));
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest(Note), Rewrite, Ct);
        Assert.Contains(chat.Prompts, p => p.Contains("You answered") && p.Contains("is not in the language of the documents") && p.Contains("line 2 is not accounted for"));
        Assert.Equal([2], Assert.Single(result.Verbatim!).Lines);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("- went by Pump Care, oiled it\n", s.Read("garden/watering.md"));
    }

    [Theory]
    [InlineData("- 오월 | 3 mm", "| 오월 | 3 mm |")]
    [InlineData("- 오월 | 3 mm | 마름", "- 오월: 3 mm, 마름")]
    public async Task Cells_become_a_row_only_where_they_fill_the_columns(string given, string expected)
    {
        using var s = Hangul().File("garden/watering.md", "# Watering 비 온 양\n\n| 어느 달 | 내린 비 |\n|---|---|\n| 사월 | 9 mm |\n\n끝.\n");
        var written = Worded.Replace("- 뒤쪽 화단에 점적 호스를 놓았다. 비가 오지 않았을 때만 물을 준다.", given);
        var result = await new Ingester(new Folder(s.Root), Chat(written)).IngestAsync(new IngestRequest(Note.Replace("drip lines on the back bed now, watering only if it has not rained", "watering in May 3 mm, dry")), Rewrite, Ct);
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
