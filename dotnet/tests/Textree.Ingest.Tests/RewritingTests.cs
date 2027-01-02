using Xunit;

namespace Textree.Ingest.Tests;

/// <summary>Ingest with <see cref="IngestOptions.Rewrite"/>: the lines are the note's own words, the model says where they go.</summary>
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

    private static string Beside(string side, string found) => "{\"lines\": [{\"line\": \"N1\"" + string.Concat(
        new[] { "number", "condition", "reason", "not", "doubt", "matter" }.Select(s => $", \"{s}\": \"{(s == side ? found : "nothing")}\"")) + "}]}";

    /// <summary>The answer that the new line with a word is told by the old line about June.</summary>
    private static string Known(string prompt, string word, string differs = "")
    {
        var lines = prompt.Split('\n');
        var n = lines.First(l => l.StartsWith('N') && l.Contains(": ") && l.Contains(word, StringComparison.OrdinalIgnoreCase)).Split(':')[0];
        var old = lines.First(l => l.Contains("| - June: every day.")).Split('|')[0];
        return $$"""{"lines": [{"line": "{{n}}", "things": [{"thing": "June", "old": [{{old}}], "differs": "{{differs}}"}]}]}""";
    }

    private static ScriptedChat Chat(string written, string pump = "document", string again = """{"lines": []}""", string document = "garden/watering.md") => new((prompt, _) =>
        Calls(prompt) ? $$"""{"names": [{"name": "{{Pump(prompt)}}", "is": "{{pump}}"}]}"""
        : Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1, 2, 3], "document": "{{Shown(prompt, document)}}"}]}"""
        : prompt.Contains("two things that are called the same") ? """{"words": []}"""
        : prompt.Contains("which of them a document says already") ? """{"lines": []}"""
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
        Assert.Contains("- drip lines on the back bed now, watering only if it has not rained\n", s.Read("garden/watering.md"));
    }

    [Fact]
    public async Task A_question_that_gets_no_answer_does_not_stop_the_note()
    {
        using var s = Garden();
        var limits = new List<int?>();
        var chat = new ScriptedChat((prompt, _) => ScriptedChat.AsksWhere(prompt) ? (prompt.Contains("You are in: the top folder") ? """{"choice":"reading"}""" : """{"choice":"here"}""")
            : prompt.Contains("\"action\"") ? """{"action":"append","item":"D1","heading":"Books"}""" : "on and on and on") { Asked = o => limits.Add(o?.MaxOutputTokens) };
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest(Note), Rewrite, Ct);
        Assert.Equal([1, 2, 3], Assert.Single(result.Verbatim!).Lines);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("- drip lines on the back bed now, watering only if it has not rained\n", s.Read("reading/books.md"));
        Assert.Contains(3000, limits);
    }

    [Theory]
    [InlineData("Saw two copies of the same photo after a phone and a tablet both renamed it at once. The library keeps both\nversions on a conflict.\n", 1)]
    // Jottings start small, each a line of its own.
    [InlineData("the phone and the tablet both renamed the same photo at once and now there are two of them\nlibrary is full\n", 2)]
    [InlineData("The phone broke\nlibrary is full\n", 2)]
    // A name in front, no full stop at the end.
    [InlineData("Cliff Bay 7 april, two hours after the storm, eleven pieces, the best one is 43 mm across\nlooked it up in the guide\n", 2)]
    public async Task A_sentence_broken_to_fit_a_width_is_one_line(string note, int count)
    {
        using var s = Garden();
        var chat = new ScriptedChat((_, _) => """{"finished": false, "parts": [{"about": "a greeting", "lines": [1, 2], "document": "talk"}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest(note), Rewrite, Ct);
        Assert.Equal(count, result.Dropped!.Count);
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
    public async Task A_line_that_names_the_document_it_is_put_into_stays_with_the_others_about_it()
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Calls(prompt) ? $$"""{"names": [{"name": "{{Pump(prompt)}}", "is": "document"}]}"""
            : Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "pump", "lines": [1, 2, 3], "document": "{{Shown(prompt, "garden/pump-care.md")}}"}, {"about": "watering", "lines": [4], "document": "{{Shown(prompt, "garden/watering.md")}}"}]}"""
            : """{"lines": [{"pieces": ["1a"], "to": "T1"}, {"pieces": ["2a"], "to": "T1"}, {"pieces": ["3a"], "to": "T1"}, {"pieces": ["4a"], "to": "T2"}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest("the pump rattles\noiled it the way Pump Care says\nstill rattles, no idea why\nsprinklers run at six\n"), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("- The pump rattles\n- Oiled it the way Pump Care says\n- Still rattles, no idea why\n", s.Read("garden/pump-care.md"));
        Assert.DoesNotContain("Oiled", s.Read("garden/watering.md"));
    }

    [Theory]
    // It is about what the line before it is about.
    [InlineData("the back bed", 8, true)]
    // The old line is about something else.
    [InlineData("", 7, true)]
    [InlineData("morning hours", 3, false)]
    public async Task What_goes_on_about_the_line_before_it_stands_under_it(string about, int after, bool under)
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "bed", "lines": [1, 2], "document": "{{Shown(prompt, "garden/watering.md")}}"}]}"""
            : prompt.Contains("two things that are called the same") ? """{"words": []}"""
        : prompt.Contains("which of them a document says already") ? """{"lines": []}"""
            : $$"""{"lines": [{"pieces": ["1a"], "about": "the back bed", "to": "T1", "after": 8}, {"pieces": ["2a"], "about": "{{about}}", "to": "T1", "after": {{after}}}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest("the back bed is dug over\nneeds manure in the morning hours\n"), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Equal(under, System.Text.RegularExpressions.Regex.IsMatch(s.Read("garden/watering.md"), "dug over\n- .*needs manure", System.Text.RegularExpressions.RegexOptions.IgnoreCase));
    }

    [Theory]
    // The model says it is there and nothing bears it out.
    [InlineData("""{"lines": []}""", true)]
    [InlineData("every", false)]
    public async Task What_is_said_to_be_there_already_is_looked_up(string checkedAgain, bool written)
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1, 2], "document": "{{Shown(prompt, "garden/watering.md")}}"}]}"""
            : prompt.Contains("which of them a document says already") ? checkedAgain == "every" ? Known(prompt, "june") : checkedAgain
            : """{"lines": [{"pieces": ["2a"], "to": "T1"}], "already": [{"pieces": ["1a"], "in": "T1", "at": 8}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest("june, watering every day\nthe hose burst\n"), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Equal(written, s.Read("garden/watering.md").Contains("- June, watering every day\n", StringComparison.Ordinal));
        Assert.Equal(written ? 0 : 1, result.Already!.Count);
    }

    [Theory]
    // It only goes by the document: it stays with what it goes on about, and links to it.
    [InlineData("", "garden/watering.md")]
    // It has news for the document.
    [InlineData("twice a year", "garden/pump-care.md")]
    public async Task A_line_that_only_goes_by_a_document_stays_with_what_it_is_about(string news, string expected)
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Calls(prompt) ? $$"""{"names": [{"name": "{{Pump(prompt)}}", "is": "document"}]}"""
            : prompt.Contains("torn from the line they belong to") ? $$"""{"lines": [{"line": "C1", "goes_on": 1, "news": "{{news}}"}]}"""
            : Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1], "document": "{{Shown(prompt, "garden/watering.md")}}"}, {"about": "pump", "lines": [2], "document": "{{Shown(prompt, "garden/pump-care.md")}}"}]}"""
            : prompt.Contains("which of them a document says already") ? """{"lines": []}"""
            : $$"""{"lines": [{"pieces": ["1a"], "to": "T1"}, {"pieces": ["2a"], "to": "{{(news.Length == 0 ? "T1" : "T2")}}"}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest("the hose needs oil in the bed\nthe oil goes in like Pump Care says, twice a year\n"), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains(news.Length == 0 ? "[[pump-care|Pump Care]]" : "The oil goes in like Pump Care says", s.Read(expected));
    }

    [Theory]
    // Set in under a line: it goes with that one, whatever the model says.
    [InlineData("the back bed is dug over\n  40 for the manure", "", true)]
    // Not clear alone: it goes with what it goes on about.
    [InlineData("the back bed is dug over\n40 for the manure", "false", true)]
    [InlineData("the back bed is dug over\n40 for the manure", "true", false)]
    public async Task A_line_is_not_torn_from_the_one_it_belongs_to(string note, string clear, bool together)
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "bed", "lines": [1], "document": "{{Shown(prompt, "garden/watering.md")}}"}, {"about": "manure", "lines": [2], "document": "{{Shown(prompt, "reading/books.md")}}"}]}"""
            : prompt.Contains("torn from the line they belong to") ? $$"""{"lines": [{"line": "C1", "goes_on": {{(clear == "false" ? "1" : "null")}}, "clear": {{(clear.Length > 0 ? clear : "true")}}, "news": ""}, {"line": "C2", "goes_on": 1, "clear": {{(clear.Length > 0 ? clear : "true")}}, "news": ""}]}"""
            : prompt.Contains("which of them a document says already") ? """{"lines": []}"""
            : $$"""{"lines": [{"pieces": ["1a"], "to": "T1"}, {"pieces": ["2a"], "to": "{{(prompt.Contains("Document T2") ? "T2" : "T1")}}"}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest(note + "\n"), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("40 for the manure", s.Read(together ? "garden/watering.md" : "reading/books.md"));
    }

    [Fact]
    public async Task A_document_that_only_shares_a_word_is_not_offered()
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Calls(prompt) ? """{"names": [{"name": "K1", "is": "thing"}]}"""
            : prompt.Contains("two things that are called the same") ? """{"words": [{"word": "W1", "in_line": "heart", "in_document": "garden pump", "same": false}]}"""
            : Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1, 2], "document": "{{Shown(prompt, "garden/watering.md")}}"}]}"""
            : prompt.Contains("two things that are called the same") ? """{"words": []}"""
        : prompt.Contains("which of them a document says already") ? """{"lines": []}"""
            : """{"lines": [{"pieces": ["1a"], "to": "T1"}, {"pieces": ["2a"], "to": "T1"}]}""");
        await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest("pump care of the heart was on the radio\nthe hose burst\n"), Rewrite, Ct);
        Assert.Contains(chat.Prompts, p => Sorts(p) && !p.Contains("garden/pump-care.md"));
    }

    [Theory]
    // Nothing new, and the old lines have every number: it is there already.
    [InlineData("june: watering every day", "", "number", "", false)]
    // Words that the old line has are nothing new.
    [InlineData("june: watering every day", "every day", "number", "", false)]
    // Where the model finds something new, the two are put side by side.
    [InlineData("june: watering every day", "from the well", "reason", "news: from the well", true)]
    // A difference that only one of the answers has is looked at too.
    [InlineData("june: watering daily", "daily, not every day", "number", "Same.", true)]
    [InlineData("june: watering daily", "daily, not every day", "number", "Same.", false, "every day")]
    // Whatever the model says at first, a number the old lines do not have is put side by side with them.
    [InlineData("june: watering every 3 day", "", "number", "news: 3", true)]
    [InlineData("june: watering every 3 day", "", "number", "same", true)]
    // An answer that is none is no "same".
    [InlineData("june: watering daily", "daily", "number", "", true)]
    // So is a doubt.
    [InlineData("june: maybe every day", "", "doubt", "same", true)]
    // What is called news is there when the old words for it are shown, and those are the old line's.
    [InlineData("june: watering daily", "daily", "number", "news: daily", false, "every day")]
    [InlineData("june: watering daily", "daily", "number", "news: daily", true, "each day")]
    public async Task What_a_document_says_already_is_not_put_in_again(string note, string news, string side, string found, bool written, string shown = "")
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1, 2], "document": "{{Shown(prompt, "garden/watering.md")}}"}]}"""
            : prompt.Contains("is said to be news") ? $$"""{"claims": [{"claim": "N1.1", "new": "{{news}}", "old": "{{shown}}", "same": true}, {"claim": "N1.2", "new": "{{news}}", "old": "{{shown}}", "same": true}]}"""
            : prompt.Contains("side by side") ? Beside(side, found)
            : prompt.Contains("which of them a document says already") ? Known(prompt, "june", news)
            : """{"lines": [{"pieces": ["1a"], "to": "T1"}, {"pieces": ["2a"], "to": "T1"}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest(note + "\nthe hose burst\n"), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("- The hose burst\n", s.Read("garden/watering.md"));
        Assert.Equal(written, s.Read("garden/watering.md").Contains("- June: " + (note.Contains("maybe") ? "maybe" : "watering"), StringComparison.Ordinal));
        Assert.Equal(written ? [] : ["- June: every day."], result.Already!.Select(a => a.There));
    }

    [Theory]
    // Looked at by itself the line tells nothing, and the folder's words for it are there.
    [InlineData("june: watering daily", "June: every day", "", false)]
    // The words shown are not the folder's.
    [InlineData("june: watering daily", "June: each day", "", true)]
    [InlineData("june: watering daily", "", "", true)]
    // It tells something.
    [InlineData("june: watering daily", "June: every day", "daily", true)]
    // A number and a doubt are looked at by the code whatever the model says.
    [InlineData("june: watering every 3 day", "June: every day", "", true)]
    [InlineData("june: maybe watering daily", "June: every day", "", true)]
    // What it is said to tell is looked for once more, and the folder's words for that are shown.
    [InlineData("june: watering daily", "June: every day", "daily", false, """{"n": 1, "there": "every day", "differs": "", "kind": "wording"}""")]
    [InlineData("june: watering daily", "", "", false, """{"n": 1, "there": "every day", "differs": "", "kind": "wording"}""")]
    // Where they stand may be copied with them.
    [InlineData("june: watering daily", "June: every day", "daily", false, """{"n": 1, "there": "garden/watering.md ## Schedule\n- June: every day.", "differs": "", "kind": "wording"}""")]
    // They are not the folder's, or it is new after all.
    [InlineData("june: watering daily", "June: every day", "daily", true, """{"n": 1, "there": "each day", "differs": "", "kind": "wording"}""")]
    [InlineData("june: watering daily", "", "", true, """{"n": 1, "there": "", "differs": "", "kind": "wording"}""")]
    [InlineData("june: watering daily", "June: every day", "daily", true, """{"n": 1, "there": "", "differs": "", "kind": "nothing there"}""")]
    [InlineData("june: watering daily", "June: every day", "daily", true, """{"n": 1, "there": "every day", "differs": "it is daily now"}""")]
    [InlineData("june: watering daily", "June: every day", "daily", true, """{"n": 1, "there": "every day", "differs": "", "kind": "amount"}""")]
    // One of two is not looked at: nothing is left out.
    [InlineData("june: watering daily", "", "daily", true, """{"n": 1, "there": "every day", "differs": "", "kind": "wording"}""")]
    // The code still looks at the numbers.
    [InlineData("june: watering every 3 day", "June: every day", "every 3", true, """{"n": 1, "there": "every day", "differs": "", "kind": "wording"}""")]
    public async Task A_line_that_seemed_new_beside_others_is_looked_at_by_itself(string note, string there, string learn, bool written, string again = "")
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1, 2], "document": "{{Shown(prompt, "garden/watering.md")}}"}]}"""
            : prompt.Contains("Said to be new:") ? $$"""{"checked": [{{again}}]}"""
            : prompt.Contains("Would the line tell this reader anything") ? prompt.Contains("hose burst") ? """{"parts": [], "learn": "it burst"}"""
                : $$"""{"parts": [{"tells": "june", "there": "{{there}}"}], "learn": "{{learn}}"}"""
            : prompt.Contains("is said to be news") ? """{"claims": []}"""
            : prompt.Contains("side by side") ? Beside("number", "news: daily")
            : prompt.Contains("which of them a document says already") ? Known(prompt, "june", "daily")
            : """{"lines": [{"pieces": ["1a"], "to": "T1"}, {"pieces": ["2a"], "to": "T1"}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest(note + "\nthe hose burst\n"), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("- The hose burst\n", s.Read("garden/watering.md"));
        Assert.Equal(written ? 0 : 1, result.Already!.Count);
        Assert.Equal(written, s.Read("garden/watering.md").Contains("atering daily", StringComparison.Ordinal) || s.Read("garden/watering.md").Contains("every 3", StringComparison.Ordinal));
    }

    [Theory]
    // The folder has all the rest of the note: what opened it opens nothing, though it reads like a doubt.
    [InlineData("june: every day\n", false)]
    // Something else of the note is put in, and the opening with it.
    [InlineData("june: every day\nthe hose burst\n", true)]
    public async Task The_opening_of_a_note_that_is_there_already_is_left_out(string rest, bool written)
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [{{string.Join(", ", Enumerable.Range(1, rest.Count(c => c == '\n') + 1))}}], "document": "{{Shown(prompt, "garden/watering.md")}}"}]}"""
            : prompt.Contains("which of them a document says already") ? Known(prompt, "june").Replace("\"lines\": [", "\"lines\": [{\"line\": \"N1\", \"things\": []}, ", StringComparison.Ordinal)
            : $$"""{"lines": [{{string.Join(", ", Enumerable.Range(1, rest.Count(c => c == '\n') + 1).Select(n => $$"""{"pieces": ["{{n}}a"], "to": "T1"}"""))}}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest("maybe somebody writes this up\n" + rest), Rewrite, Ct);
        if (result.Plan is { } plan)
        {
            Assert.True(new Folder(s.Root).Apply(plan).Ok);
        }
        Assert.Equal(written, s.Read("garden/watering.md").Contains("aybe somebody", StringComparison.Ordinal));
        Assert.Single(result.Already!);
        Assert.Equal(!written, result.Dropped?.Any(d => d.Text.Contains("maybe somebody")) ?? false);
    }

    [Theory]
    // The reader is sent to the document: the line ties the two together, whatever the document says already.
    [InlineData("""{"left_out": "how", "is": "written"}""", "and the pump care too", true)]
    // It only names a thing that is called like the document.
    [InlineData("""{"is": "thing"}""", "and the pump care too", false)]
    // An answer that is none keeps the line.
    [InlineData("""{"lines": []}""", "and the pump care too", true)]
    // It says itself that there is something to read: nobody is asked.
    [InlineData("""{"is": "thing"}""", "as the pump care page has it", true)]
    public async Task A_line_that_sends_the_reader_to_a_document_is_kept_though_it_is_there_already(string sends, string words, bool written)
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Calls(prompt) ? $$"""{"names": [{"name": "{{Pump(prompt)}}", "is": "document"}]}"""
            : prompt.Contains("a piece of writing that the line leans on") ? sends
            : Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1, 2], "document": "{{Shown(prompt, "garden/watering.md")}}"}]}"""
            : prompt.Contains("which of them a document says already") ? Known(prompt, "june")
            : """{"lines": [{"pieces": ["1a"], "to": "T1"}, {"pieces": ["2a"], "to": "T1"}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest($"june: every day, {words}\nthe hose burst\n"), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Equal(written, s.Read("garden/watering.md").Contains("ump care", StringComparison.OrdinalIgnoreCase));
        Assert.Equal(written ? 0 : 1, result.Already!.Count);
    }

    [Theory]
    [InlineData("the coat goes back", "coat", 4)]
    [InlineData("the coats go back", "coat", 4)]
    [InlineData("a raincoat", "coat", -1)]
    [InlineData("coating", "coat", -1)]
    [InlineData("어제 온실에서는 추웠다", "온실", 3)]
    [InlineData("온실장 이야기", "온실", -1)]
    [InlineData("비온실", "온실", -1)]
    public void A_name_is_found_as_a_word_of_its_own(string text, string name, int at) => Assert.Equal(at, Ingester.Word(text, name));

    [Theory]
    // The same hour by either clock.
    [InlineData("Opens at 16:00.", "opens at 4", true)]
    [InlineData("문은 오후 4시에 연다.", "16:00에 열어", true)]
    [InlineData("Opens at 4 pm.", "opens at 16:00", true)]
    [InlineData("Opens at 16:30.", "opens at 4:30", true)]
    [InlineData("Opens at 16:00.", "opens at 5", false)]
    [InlineData("It takes 4시간.", "16:00", false)]
    // "You can" is no doubt; "it can be" is one.
    [InlineData("물은 아침에 준다.", "아침에 물을 줄 수 있고", true)]
    [InlineData("물은 아침에 준다.", "저녁일 수 있다", false)]
    // What is waited for is not sure in the old line either.
    [InlineData("We are waiting for the new pump.", "maybe the new pump comes", true)]
    public void A_line_is_covered_when_no_number_and_no_doubt_is_new(string old, string line, bool covered) =>
        Assert.Equal(covered, Ingester.Covers([old], [new Copying.Piece(1, 0, line, "")]));

    [Theory]
    [InlineData("june: every 3 days", "every day", "every 3 days", 1)]
    // Words that are in neither line show nothing.
    [InlineData("june: every 3 days", "daily", "every 3 days", 0)]
    [InlineData("june: every 3 days", "every day", "twice a week", 0)]
    public async Task An_old_line_that_no_longer_holds_is_told_when_both_lines_show_it(string note, string was, string now, int told)
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1, 2], "document": "{{Shown(prompt, "garden/watering.md")}}"}]}"""
            : prompt.Contains("no longer true once a new line is") ? $$"""{"over": [{"line": "N1", "old": {{prompt.Split('\n').First(l => l.Contains("June: every day")).Split('|')[0].Trim()}}, "was": "{{was}}", "now": "{{now}}"}]}"""
            : prompt.Contains("is said to be news") ? """{"claims": []}"""
            : prompt.Contains("side by side") ? Beside("number", "news: 3")
            : prompt.Contains("which of them a document says already") ? Known(prompt, "june", "every 3 days")
            : """{"lines": [{"pieces": ["1a"], "to": "T1"}, {"pieces": ["2a"], "to": "T1"}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest(note + "\nthe hose burst\n"), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("- June: every day.\n", s.Read("garden/watering.md"));
        Assert.Equal(told, result.StandsBeside!.Count);
        Assert.All(result.StandsBeside, b => Assert.Equal(("garden/watering.md", "- June: every day."), (b.Path, b.Text)));
    }

    [Theory]
    [InlineData("바로 마셔도 되죠", true)]
    [InlineData("내일도 여나요", true)]
    [InlineData("사흘은 묵혀야 맛이 나요", false)]
    [InlineData("저는 집에 가요", false)]
    [InlineData("did she water the bed", true)]
    [InlineData("Cy did it on friday", false)]
    public void A_question_is_told_from_an_answer(string text, bool asks) => Assert.Equal(asks, new Copying.Piece(1, 0, text, "Ada").Asks);

    [Fact]
    public async Task A_question_goes_where_its_answer_goes()
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Calls(prompt) ? """{"names": []}"""
            : Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1, 2, 3], "document": "{{Shown(prompt, "garden/watering.md")}}"}]}"""
            : prompt.Contains("which of them a document says already") ? """{"lines": []}"""
            : """{"lines": [{"pieces": ["1a", "2a"], "to": "T1"}, {"pieces": ["3a"], "to": "T1"}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest("Ada: the hose burst\nAda: who watered the back bed?\nBo: Cy did it on friday\n"), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        var lines = s.Read("garden/watering.md").Split('\n');
        Assert.Contains(lines, l => l.Contains("ho watered the back bed?") && l.Contains("Cy did it on friday"));
        Assert.Contains(lines, l => l.Contains("hose burst") && !l.Contains("ho watered"));
    }

    [Fact]
    public async Task A_sentence_the_old_lines_have_nothing_of_is_put_in_whatever_the_model_says()
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1, 2], "document": "{{Shown(prompt, "garden/watering.md")}}"}]}"""
            : prompt.Contains("is said to be news") ? """{"claims": []}"""
            : prompt.Contains("side by side") ? Beside("matter", "news: the ladder")
            : prompt.Contains("which of them a document says already") ? Known(prompt, "june")
            : """{"lines": [{"pieces": ["1a", "1b"], "to": "T1"}, {"pieces": ["2a"], "to": "T1"}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest("june: watering every day. neighbours borrow the long ladder sometimes\nthe hose burst\n"), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("eighbours borrow the long ladder", s.Read("garden/watering.md"));
        Assert.Empty(result.Already!);
    }

    [Fact]
    public async Task The_opening_of_a_note_is_left_out_when_all_the_rest_is_there_already()
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1, 2], "document": "{{Shown(prompt, "garden/watering.md")}}"}]}"""
            : prompt.Contains("which of them a document says already") ? Known(prompt, "june")[..^2] + """, {"line": "N1", "things": []}]}"""
            : """{"lines": [{"pieces": ["1a"], "to": "T1"}, {"pieces": ["2a"], "to": "T1"}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest("once more for those in the back\njune: watering every day\n"), Rewrite, Ct);
        Assert.Equal(Watering, s.Read("garden/watering.md"));
        Assert.True(result.Plan is null || new Folder(s.Root).Apply(result.Plan).Ok);
        Assert.Equal(Watering, s.Read("garden/watering.md"));
        Assert.Equal(1, Assert.Single(result.Dropped!).Line);
        Assert.Equal(2, Assert.Single(result.Already!).Line);
    }

    [Theory]
    [InlineData("garden group 4 june, five of us", "closed 20:50", true)]
    [InlineData("정원 모임 6월 4일", "저녁 9시쯤 끝", true)]
    // It closes something else, or there was no meeting.
    [InlineData("garden group 4 june, five of us", "closed the gate for good on 5 june, nobody uses it", false)]
    [InlineData("garden group 4 june, five of us", "the pump man came, done by 9", false)]
    public async Task When_a_meeting_ended_stands_with_the_meeting(string first, string last, bool with)
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1], "document": "{{Shown(prompt, "garden/watering.md")}}"}, {"about": "pump", "lines": [2, 3], "document": "{{Shown(prompt, "garden/pump-care.md")}}"}]}"""
            : prompt.Contains("torn from the line they belong to") || prompt.Contains("which of them a document says already") ? """{"lines": []}"""
            : """{"lines": [{"pieces": ["1a"], "to": "T1"}, {"pieces": ["2a"], "to": "T2"}, {"pieces": ["3a"], "to": "T2"}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest($"{first}\nthe pump drips\n{last}\n"), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Equal(with, s.Read("garden/watering.md").Contains(last[1..], StringComparison.Ordinal));
        Assert.Equal(!with, s.Read("garden/pump-care.md").Contains(last[1..], StringComparison.Ordinal));
    }

    [Theory]
    [InlineData("the hose burst, 3 metres gone", "closed 20:50")]
    [InlineData("the hose burst", "all done by half past nine")]
    [InlineData("the hose burst, nobody noticed till sunday", "네 시 반에 끝")]
    [InlineData("the new hose is longer, that is good on saturdays", "저녁 열한시쯤 끝남")]
    public async Task When_something_ended_that_nobody_named_is_left_out_and_said(string first, string last)
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1], "document": "{{Shown(prompt, "garden/watering.md")}}"}, {"about": "pump", "lines": [2, 3], "document": "{{Shown(prompt, "garden/pump-care.md")}}"}]}"""
            : prompt.Contains("torn from the line they belong to") || prompt.Contains("which of them a document says already") ? """{"lines": []}"""
            : """{"lines": [{"pieces": ["1a"], "to": "T1"}, {"pieces": ["2a"], "to": "T2"}, {"pieces": ["3a"], "to": "T2"}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest($"{first}\nthe pump drips\n{last}\n"), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Equal((3, last), (Assert.Single(result.Dropped!).Line, result.Dropped![0].Text));
        Assert.Contains("he pump drips", s.Read("garden/pump-care.md"));
    }

    [Theory]
    // Out of the line before it, but not out of the one after it, nor out of nowhere.
    [InlineData("back bed drip lines", "Back bed drip lines: Leave them off till friday")]
    [InlineData("ladder", "- Leave them off till friday")]
    [InlineData("season", "- Leave them off till friday")]
    public async Task What_stands_in_front_of_a_line_was_told_before_it(string about, string expected)
    {
        using var s = Garden();
        var chat = Chat($$"""{"lines": [{"pieces": ["1a"], "to": "T1"}, {"pieces": ["2a"], "about": "{{about}}", "to": "T1"}, {"pieces": ["3a"], "to": "T1"}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest("drip lines on the back bed\nleave them off till friday\nthe ladder is broken\n"), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains(expected, s.Read("garden/watering.md"));
    }

    [Theory]
    // It would say more than the lines do.
    [InlineData("Rent increase", "rent-increase.md", "garden/rent.md", "# Rent\n")]
    [InlineData("Yearly settlement", "yearly-settlement.md", "garden/the-rent-is-900-from.md", "# The rent is 900 from\n")]
    [InlineData("Rent from May", "rent.md", "garden/rent.md", "# Rent from May\n")]
    public async Task A_new_document_is_named_by_what_its_lines_say(string title, string name, string path, string heading)
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Sorts(prompt) ? """{"finished": false, "parts": [{"about": "the rent", "lines": [1], "document": "none"}]}"""
            : ScriptedChat.AsksWhere(prompt) ? (prompt.Contains("You are in: the top folder") ? """{"choice":"garden"}""" : """{"choice":"here"}""")
            : prompt.Contains("\"action\"") ? $$"""{"action":"new_document","name":"{{name}}","title":"{{title}}"}"""
            : prompt.Contains("torn from the line they belong to") || prompt.Contains("which of them a document says already") ? """{"lines": []}"""
            : """{"lines": [{"pieces": ["1a"], "to": "T1"}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest("the rent is 900 from may\n"), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.StartsWith(heading, s.Read(path));
    }

    [Theory]
    [InlineData("they want two as well", "garden/watering.md")]
    [InlineData("그 사람들도 둘 달라고 함", "garden/watering.md")]
    // It names the document it was sorted into.
    [InlineData("it needs the pump first", "garden/pump-care.md")]
    public async Task A_line_about_those_of_the_line_before_goes_with_it(string line, string where)
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1], "document": "{{Shown(prompt, "garden/watering.md")}}"}, {"about": "other", "lines": [2, 3], "document": "{{Shown(prompt, "garden/pump-care.md")}}"}]}"""
            : prompt.Contains("torn from the line they belong to") || prompt.Contains("which of them a document says already") ? """{"lines": []}"""
            : """{"lines": [{"pieces": ["1a"], "to": "T1"}, {"pieces": ["2a"], "to": "T2"}, {"pieces": ["3a"], "to": "T2"}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest($"the neighbours borrow the hose\n{line}\noil is nearly gone\n"), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains(line[1..], s.Read(where));
    }

    [Theory]
    // The part named after the pump begins a line too late.
    [InlineData("pump leaves", "garden/pump-care.md")]
    // The line has something of its own part's name, too.
    [InlineData("pump and hose", "garden/watering.md")]
    [InlineData("other work", "garden/watering.md")]
    public async Task A_line_counted_into_the_part_before_goes_to_the_one_that_is_named_after_it(string name, string where)
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "hose", "lines": [1, 2], "document": "{{Shown(prompt, "garden/watering.md")}}"}, {"about": "{{name}}", "lines": [3], "document": "{{Shown(prompt, "garden/pump-care.md")}}"}]}"""
            : prompt.Contains("torn from the line they belong to") || prompt.Contains("which of them a document says already") ? """{"lines": []}"""
            : """{"lines": [{"pieces": ["1a"], "to": "T1"}, {"pieces": ["2a"], "to": "T1"}, {"pieces": ["3a"], "to": "T2"}]}""");
        var second = name.Contains("hose") ? "the pump is full of leaves, hose off" : "the pump is full of leaves";
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest($"the hose burst\n{second}\na bucket took all of that on monday, one hour\n"), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("ull of leaves", s.Read(where));
    }

    [Theory]
    [InlineData("""{"lines": [{"line": "C2", "goes_on": 2, "clear": false}, {"line": "C3", "goes_on": 3, "clear": false}]}""")]
    // The model finds them clear, but they have nothing of the document they were sorted into.
    [InlineData("""{"lines": []}""")]
    public async Task An_answer_in_a_chat_goes_where_its_question_went(string torn)
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1, 3, 4], "document": "{{Shown(prompt, "garden/watering.md")}}"}, {"about": "pump", "lines": [2], "document": "{{Shown(prompt, "garden/pump-care.md")}}"}]}"""
            : prompt.Contains("torn from the line they belong to") ? torn
            : prompt.Contains("which of them a document says already") ? """{"lines": []}"""
            : """{"lines": [{"pieces": ["1a"], "to": "T1"}, {"pieces": ["2a"], "to": "T2"}, {"pieces": ["3a"], "to": "T2"}, {"pieces": ["4a"], "to": "T2"}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest("Ada: the hose burst this morning again\nBo: the pump is full of leaves\nAda: do we want a bigger one\nBo: cross that bridge when we get there\n"), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("bigger one", s.Read("garden/pump-care.md"));
        Assert.Contains("cross that bridge", s.Read("garden/pump-care.md"), StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("bridge", s.Read("garden/watering.md"));
    }

    [Fact]
    public async Task A_line_that_follows_a_document_is_not_put_into_it()
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Calls(prompt) ? $$"""{"names": [{"name": "{{Pump(prompt)}}", "is": "document"}]}"""
            : Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1, 3], "document": "{{Shown(prompt, "garden/watering.md")}}"}, {"about": "pump", "lines": [2], "document": "{{Shown(prompt, "garden/pump-care.md")}}"}]}"""
            // It says the line goes on about itself: about the one before it, then.
            : prompt.Contains("torn from the line they belong to") ? """{"lines": [{"line": "C1", "goes_on": 2, "clear": true, "news": ""}]}"""
            : Good);
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest(Note), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("[[pump-care|Pump Care]]", s.Read("garden/watering.md"));
    }

    [Theory]
    // The name is what the line is about, or the line has a date of its own: it stays where it was sorted to.
    [InlineData("pump care is on mondays now", 2, "true", "garden/pump-care.md")]
    [InlineData("the pump goes off on 3 may, like Pump Care says", 2, "true", "garden/pump-care.md")]
    [InlineData("pump care costs 40", 1, "false", "garden/pump-care.md")]
    // It follows the document in what the line before tells.
    [InlineData("done like Pump Care says", 2, "true", "garden/watering.md")]
    public async Task Only_a_line_that_looks_into_a_document_leaves_it(string line, int goesOn, string clear, string expected)
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Calls(prompt) ? $$"""{"names": [{"name": "{{Pump(prompt)}}", "is": "document"}]}"""
            : Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1], "document": "{{Shown(prompt, "garden/watering.md")}}"}, {"about": "pump", "lines": [2], "document": "{{Shown(prompt, "garden/pump-care.md")}}"}]}"""
            : prompt.Contains("torn from the line they belong to") ? $$"""{"lines": [{"line": "C1", "goes_on": {{goesOn}}, "clear": {{clear}}, "news": ""}]}"""
            : prompt.Contains("which of them a document says already") ? """{"lines": []}"""
            : $$"""{"lines": [{"pieces": ["1a"], "to": "T1"}, {"pieces": ["2a"], "to": "{{(prompt.Contains("Document T2") ? "T2" : "T1")}}"}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest($"the hose burst at the back bed\n{line}\n"), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains(line[^5..], s.Read(expected));
    }

    [Theory]
    [InlineData("\"2a\"")]
    // The model puts the question in a line and leaves it out, both.
    [InlineData("\"1a\", \"2a\"")]
    public async Task A_question_that_is_answered_stands_once_before_its_answer(string pieces)
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1, 2], "document": "{{Shown(prompt, "garden/watering.md")}}"}]}"""
            : prompt.Contains("which of them a document says already") ? """{"lines": []}"""
            : $$"""{"lines": [{"pieces": [{{pieces}}], "to": "T1"}], "left_out": [{"pieces": ["1a"], "why": "a question"}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest("Ada: who watered the back bed?\nBo: Cy did it on friday\n"), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Equal(2, s.Read("garden/watering.md").Split("ho watered the back bed").Length);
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

    [Theory]
    [InlineData("Start with [[watering]], then [[soil]] and [tools](garden/tools.md).", false)]
    [InlineData("What we grow and when it is watered.", true)]
    public async Task A_top_document_that_only_leads_to_the_others_is_no_place_for_a_line(string top, bool shown)
    {
        using var s = Garden().File("README.md", $"# Home\n\nThe garden and its seedlings. {top}\n").File("garden/soil.md", "# Soil\n\nClay.\n").File("garden/tools.md", "# Tools\n\nA spade.\n");
        var chat = new ScriptedChat((_, _) => """{"finished": false, "parts": [{"about": "a greeting", "lines": [1], "document": "talk"}]}""");
        await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest("the garden and its seedlings, monday"), Rewrite, Ct);
        Assert.Equal(shown, chat.Prompts.First(Sorts).Contains("README.md"));
    }

    [Fact]
    public async Task Small_talk_alone_is_nothing_to_file()
    {
        using var s = Garden();
        var chat = new ScriptedChat((_, _) => """{"finished": false, "parts": [{"about": "a greeting", "lines": [1], "document": "talk"}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest("hi all, happy friday"), Rewrite, Ct);
        Assert.Equal(("empty", "a greeting"), (result.Outcome, Assert.Single(result.Dropped!).Why));
    }

    [Theory]
    [InlineData("work-log-2023-10-27", "Work log 2023-10-27", "garden/work-log.md", "# Work log\n")]
    [InlineData("pump-2-log", "Pump 2 log", "garden/pump-2-log.md", "# Pump 2 log\n")]
    public async Task A_new_document_is_not_named_by_a_day_the_note_does_not_have(string name, string title, string path, string heading)
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Sorts(prompt) ? """{"finished": false, "parts": [{"about": "the pump", "lines": [1, 2], "document": "none"}]}"""
            : ScriptedChat.AsksWhere(prompt) ? (prompt.Contains("You are in: the top folder") ? """{"choice":"garden"}""" : """{"choice":"here"}""")
            : prompt.Contains("\"action\"") ? $$"""{"action":"new_document","name":"{{name}}","title":"{{title}}"}"""
            : prompt.Contains("torn from the line they belong to") || prompt.Contains("which of them a document says already") ? """{"lines": []}"""
            : """{"lines": [{"pieces": ["1a"], "to": "T1"}, {"pieces": ["2a"], "to": "T1"}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest("work log: pump no. 2 leaks at the seal\nnobody has a spare seal\n"), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.StartsWith(heading, s.Read(path));
    }

    [Fact]
    public async Task A_day_is_no_small_talk()
    {
        using var s = Garden();
        var chat = new ScriptedChat((prompt, _) => Sorts(prompt) ? $$"""{"finished": false, "parts": [{"about": "watering", "lines": [1], "document": "{{Shown(prompt, "garden/watering.md")}}"}, {"about": "a chat", "lines": [2, 3], "document": "talk"}]}"""
            : ScriptedChat.AsksWhere(prompt) ? (prompt.Contains("You are in: the top folder") ? """{"choice":"reading"}""" : """{"choice":"here"}""")
            : prompt.Contains("\"action\"") ? """{"action":"append","item":"D1","heading":"Books"}"""
            : prompt.Contains("torn from the line they belong to") || prompt.Contains("which of them a document says already") ? """{"lines": []}"""
            : """{"lines": [{"pieces": ["1a"], "to": "T1"}, {"pieces": ["2a"], "to": "T1"}], "left_out": [{"pieces": ["3a"], "why": "a joke"}]}""");
        var result = await new Ingester(new Folder(s.Root), chat).IngestAsync(new IngestRequest("the hose burst at the back bed\nthe soil book has to go back to the library by march 9\nhungry lol\n"), Rewrite, Ct);
        Assert.True(new Folder(s.Root).Apply(result.Plan!).Ok);
        Assert.Contains("library by march 9", s.Read("reading/books.md"));
        Assert.Equal(3, Assert.Single(result.Dropped!).Line);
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
