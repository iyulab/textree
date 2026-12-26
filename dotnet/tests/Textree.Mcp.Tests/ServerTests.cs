using System.Text.Json;
using System.Text.Json.Nodes;
using ModelContextProtocol.Client;
using ModelContextProtocol.Protocol;
using Xunit;

namespace Textree.Mcp.Tests;

/// <summary>A folder in the temporary directory, removed afterwards.</summary>
public sealed class Scratch : IDisposable
{
    public Scratch()
    {
        Root = Path.Combine(Path.GetTempPath(), "textree-mcp-test-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(Root);
    }

    public string Root { get; }

    public Scratch File(string path, string text)
    {
        var full = Path.Combine(Root, path);
        Directory.CreateDirectory(Path.GetDirectoryName(full)!);
        System.IO.File.WriteAllText(full, text);
        return this;
    }

    public string Read(string path) => System.IO.File.ReadAllText(Path.Combine(Root, path));

    public bool Exists(string path) => System.IO.File.Exists(Path.Combine(Root, path));

    /// <summary>Names and bytes of every file.</summary>
    public string State() => string.Join("\n", Directory
        .EnumerateFiles(Root, "*", SearchOption.AllDirectories)
        .Order(StringComparer.Ordinal)
        .Select(f => Path.GetRelativePath(Root, f) + "=" + Convert.ToBase64String(System.IO.File.ReadAllBytes(f))));

    public void Dispose()
    {
        try { Directory.Delete(Root, recursive: true); } catch (IOException) { }
    }
}

public sealed class ServerTests
{
    private static async Task<McpClient> Start(Scratch s, params string[] more)
    {
        var server = Path.Combine(AppContext.BaseDirectory, "Textree.Mcp.Server.dll");
        var transport = new StdioClientTransport(new StdioClientTransportOptions
        {
            Name = "textree",
            Command = "dotnet",
            Arguments = [server, "--root", s.Root, .. more],
        });
        return await McpClient.CreateAsync(transport, cancellationToken: TestContext.Current.CancellationToken);
    }

    private static Scratch Folder() => new Scratch()
        .File("index.md", "# Index\n\nSee [trip](notes/trip.md) and [[plan]].\n")
        .File("notes/trip.md", "# Trip\n\nBack to [[index]].\n")
        .File("plan.md", "# Plan\n\nThe [[trip]].\n");

    private static Task<CallToolResult> Call(McpClient client, string tool, object? args = null)
    {
        var arguments = args is null
            ? new Dictionary<string, object?>()
            : JsonSerializer.SerializeToElement(args).EnumerateObject().ToDictionary(p => p.Name, p => (object?)p.Value);
        return client.CallToolAsync(tool, arguments, cancellationToken: TestContext.Current.CancellationToken).AsTask();
    }

    private static string Text(CallToolResult r) => ((TextContentBlock)r.Content[0]).Text;

    private static string PlanId(CallToolResult r) => r.StructuredContent!.Value.GetProperty("plan_id").GetString()!;

    private static readonly string[] Names =
    [
        "add_document", "apply_plan", "check", "delete", "edit_section", "find", "merge", "move", "plan_changes", "prepare",
        "read_document", "related", "replace_document", "review", "split", "tree",
    ];

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public async Task Lists_its_tools_with_safety_hints_and_ingest_only_with_a_language_model(bool model)
    {
        using var s = Folder();
        await using var client = model
            ? await Start(s, "--llm-endpoint", "http://127.0.0.1:9/v1", "--llm-model", "none")
            : await Start(s);
        var tools = await client.ListToolsAsync(cancellationToken: TestContext.Current.CancellationToken);
        var expected = model ? Names.Append("ingest") : Names;
        Assert.Equal(expected.Order(StringComparer.Ordinal), tools.Select(t => t.Name).Order(StringComparer.Ordinal));
        foreach (var tool in tools)
        {
            Assert.Matches("^[a-zA-Z0-9_-]+$", tool.Name);
            var a = tool.ProtocolTool.Annotations!;
            var writes = tool.Name == "apply_plan";
            Assert.Equal(!writes, a.ReadOnlyHint);
            Assert.Equal(writes, a.DestructiveHint);
            Assert.True(a.IdempotentHint);
            // Only ingest reaches outside: it calls the configured language model.
            Assert.Equal(tool.Name == "ingest", a.OpenWorldHint);
        }
    }

    [Fact]
    public async Task What_is_found_can_be_read_by_its_line()
    {
        using var s = Folder().File("notes/pump.md", "# Pump\n\n## Notes\n\nBuy oil.\n\n## Notes\n\nThe valve sticks in winter.\n");
        await using var client = await Start(s);
        var found = await Call(client, "find", new { query = "sticking valves in winter" });
        Assert.Null(found.StructuredContent);
        var hit = JsonNode.Parse(Text(found))!["hits"]![0]!;
        Assert.Equal("notes/pump.md", hit["path"]!.GetValue<string>());
        var page = await Call(client, "read_document", new { path = "notes/pump.md", line = hit["line"]!.GetValue<int>() });
        Assert.Equal("## Notes\n\nThe valve sticks in winter.\n", JsonNode.Parse(Text(page))!["text"]!.GetValue<string>());
        var related = JsonNode.Parse(Text(await Call(client, "related", new { path = "plan.md" })))!;
        Assert.Equal("linked_from", related["related"]![0]!["why"]![0]!["how"]!.GetValue<string>());
    }

    [Fact]
    public async Task A_document_is_read_to_its_end_in_pages_and_a_change_in_between_is_stale()
    {
        var text = string.Concat(Enumerable.Range(0, 400).Select(i => $"문장 {i} with \"words\".\n\n"));
        using var s = new Scratch().File("long.md", text);
        await using var client = await Start(s);
        var whole = "";
        string? next = null, second = null;
        do
        {
            var page = JsonNode.Parse(Text(await Call(client, "read_document", new { path = "long.md", next, max_tokens = 1000 })))!;
            whole += page["text"]!.GetValue<string>();
            next = page["next"]?.GetValue<string>();
            second ??= next;
        }
        while (next is not null);
        Assert.Equal(text, whole);
        s.File("long.md", "New.\n\n" + text);
        var stale = await Call(client, "read_document", new { path = "long.md", next = second });
        Assert.True(stale.IsError);
        Assert.StartsWith("stale: long.md\n", Text(stale));
    }

    [Fact]
    public async Task A_new_text_is_prepared_planned_as_one_change_and_applied_by_id()
    {
        using var s = Folder();
        await using var client = await Start(s);
        var material = JsonNode.Parse(Text(await Call(client, "prepare", new { text = "Back to [[index]].\n\nPack the tent." })))!;
        Assert.Equal("notes/trip.md", material["known"]![0]!["at"]!["path"]!.GetValue<string>());
        Assert.Equal(2, material["new"]![0]!.GetValue<int>());
        var before = s.State();
        var plan = await Call(client, "plan_changes", new
        {
            operations = new object[]
            {
                new { op = "add", path = "notes/packing.md", content = "# Packing\n\nPack the tent.\n" },
                new { op = "append", path = "notes/trip.md", content = "See [[packing]]." },
            },
        });
        Assert.NotEqual(true, plan.IsError);
        Assert.Equal(before, s.State());
        var applied = await Call(client, "apply_plan", new { plan_id = PlanId(plan) });
        Assert.NotEqual(true, applied.IsError);
        Assert.Equal("# Trip\n\nBack to [[index]].\n\nSee [[packing]].\n", s.Read("notes/trip.md"));
        Assert.True(s.Exists("notes/packing.md"));
        // The id runs the same checks as the plan.
        var again = await Call(client, "apply_plan", new { plan_id = PlanId(plan) });
        Assert.True(again.IsError);
        Assert.StartsWith("stale: ", Text(again));
    }

    [Fact]
    public async Task With_the_text_a_plan_says_what_became_of_it_and_applying_it_by_id_says_where()
    {
        const string source = "back home by 7 on Friday\nthe tent leaks, bought tape at Tolvane\n";
        using var s = Folder();
        await using var client = await Start(s);
        object[] operations = [new { op = "append", path = "notes/trip.md", content = "Home on Friday by 7.\n\nSunscreen protects everybody's shoulders." }];
        var plain = await Call(client, "plan_changes", new { operations });
        Assert.False(plain.StructuredContent!.Value.TryGetProperty("compared", out _));
        var plan = await Call(client, "plan_changes", new { operations, source });
        Assert.NotEqual(PlanId(plain), PlanId(plan));
        var shown = JsonNode.Parse(Text(plan))!.AsObject();
        Assert.Equal(["plan_id", "compared"], shown.Select(p => p.Key).Take(2));
        var compared = shown["compared"]!;
        Assert.Contains("Words are compared, not meaning", compared["note"]!.GetValue<string>());
        Assert.Equal(2, Assert.Single(compared["missing"]!.AsArray())!["line"]!.GetValue<int>());
        var added = Assert.Single(compared["added"]!.AsArray())!;
        Assert.Equal(("notes/trip.md", 7), (added["path"]!.GetValue<string>(), added["line"]!.GetValue<int>()));
        var hash = Convert.ToHexStringLower(System.Security.Cryptography.SHA256.HashData(System.Text.Encoding.UTF8.GetBytes(source)));
        Assert.Equal(hash, compared["source"]!.GetValue<string>());

        var applied = JsonNode.Parse(Text(await Call(client, "apply_plan", new { plan_id = PlanId(plan) })))!;
        Assert.Equal(hash, applied["source"]!.GetValue<string>());
        Assert.True(JsonNode.DeepEquals(compared["placed"], applied["placed"]));
        var home = applied["placed"]![0]!;
        Assert.Equal("Home on Friday by 7.", s.Read(home["path"]!.GetValue<string>()).Split('\n')[home["at"]!.GetValue<int>() - 1]);
        Assert.Null(applied["placed"]![1]!["path"]);
        // Nothing but the document was written.
        Assert.Equal(3, s.State().Split('\n').Length);
    }

    [Theory]
    [InlineData("add_document")]
    [InlineData("replace_document")]
    [InlineData("edit_section")]
    public async Task Every_tool_that_writes_text_compares_it_and_the_plan_itself_still_applies(string tool)
    {
        using var s = Folder();
        await using var client = await Start(s);
        var path = tool == "add_document" ? "tent.md" : "plan.md";
        const string content = "The [[trip]]. The tent leaks.", source = "tent leaks; call Tolvane";
        var plan = await Call(client, tool, tool == "edit_section" ? new { path, heading = "Plan", content, source } : new { path, content, source });
        var shown = JsonNode.Parse(Text(plan))!;
        Assert.Contains("Tolvane", shown["compared"]!["missing"]!.ToJsonString());
        var applied = await Call(client, "apply_plan", new { plan = shown });
        Assert.NotEqual(true, applied.IsError);
        Assert.Null(JsonNode.Parse(Text(applied))!["placed"]);
        Assert.Contains("The tent leaks.", s.Read(path));
    }

    [Fact]
    public async Task Apply_plan_takes_a_plan_or_the_id_of_one_it_keeps()
    {
        using var s = Folder();
        await using var client = await Start(s);
        Assert.Equal("error: give plan_id or plan, one of them\n", Text(await Call(client, "apply_plan")));
        Assert.Equal("error: no plan abc is kept; make the plan again\n", Text(await Call(client, "apply_plan", new { plan_id = "abc" })));
        var refused = await Call(client, "delete", new { path = "plan.md" });
        Assert.Single(refused.Content);
    }

    [Fact]
    public async Task Every_reading_tool_stays_within_its_default_room_on_a_large_folder()
    {
        using var s = new Scratch();
        for (var i = 0; i < 400; i++)
        {
            s.File($"area-{i % 9}/note-{i}.md", $"# Note {i}\n\n#tag{i % 5} 펌프 기록 [[gone-{i}]] [[note-{(i + 9) % 400}]]\n\n" + string.Concat(Enumerable.Repeat("Oil the \"pump\" 밸브.\n", i)));
        }
        await using var client = await Start(s);
        foreach (var (tool, args, room) in new (string, object, int)[]
        {
            ("find", new { query = "pump 펌프 oil" }, 3000),
            ("read_document", new { path = "area-3/note-399.md" }, 6000),
            ("related", new { path = "area-3/note-399.md" }, 3000),
            ("tree", new { }, 3000),
            ("check", new { }, 3000),
            ("review", new { }, 3000),
            ("prepare", new { text = "Oil the pump.\n\n펌프 기록" }, 4000),
        })
        {
            var text = Text(await Call(client, tool, args));
            Assert.InRange(Estimated(text), 1, room);
        }
    }

    [Fact]
    public async Task A_review_takes_its_limits_from_the_caller()
    {
        using var s = Folder().File("notes/again.md", "# Again\n\nBack to [[index]].\n");
        await using var client = await Start(s);
        var all = JsonNode.Parse(Text(await Call(client, "review")))!;
        Assert.Equal(["notes/again.md", "notes/trip.md"], all["repeated"]![0]!["documents"]!.AsArray().Select(d => d!.GetValue<string>()));
        var limited = JsonNode.Parse(Text(await Call(client, "review", new { measure = "wide", over_children = 100 })))!;
        Assert.Empty(limited["wide"]!.AsArray());
        Assert.Null(limited["long"]);
        Assert.True((await Call(client, "review", new { measure = "loose" })).IsError);
    }

    [Fact]
    public async Task Characters_are_not_escaped_where_json_does_not_ask_for_it()
    {
        const string text = "🔧 done\u00A0🟢 \u2028 \\uD83D \\\\u0041 \"q\" \t\u0001 끝\n";
        using var s = new Scratch().File("a.md", text);
        await using var client = await Start(s);
        var json = Text(await Call(client, "read_document", new { path = "a.md" }));
        Assert.Equal(text, JsonNode.Parse(json)!["text"]!.GetValue<string>());
        Assert.Contains("🔧 done\u00A0🟢", json);
    }

    /// <summary>The engine's estimate (see <c>look::size</c>).</summary>
    private static int Estimated(string text) => (int)Math.Ceiling(text.EnumerateRunes().Sum(r => r.Value switch
    {
        ' ' => 1,
        >= '0' and <= '9' => 6,
        (>= 'a' and <= 'z') or (>= 'A' and <= 'Z') => 2,
        < 128 => 3,
        _ => 6,
    }) / 6.0);

    [Fact]
    public async Task Text_results_carry_letters_and_marks_as_written_not_as_escapes()
    {
        using var s = new Scratch().File("회의.md", "# 회의록\n\n`코드` & <태그> 'café' + 日本\n");
        await using var client = await Start(s);
        var read = Text(await Call(client, "read_document", new { path = "회의.md" }));
        Assert.Contains("`코드` & <태그> 'café' + 日本", read);
        Assert.DoesNotContain("\\u", read);
        var plan = await Call(client, "move", new { from = "회의.md", to = "보관/회의.md" });
        Assert.DoesNotContain("\\u", Text(plan));
        var applied = await Call(client, "apply_plan", new { plan = JsonNode.Parse(Text(plan)) });
        Assert.NotEqual(true, applied.IsError);
        Assert.True(s.Exists("보관/회의.md"));
    }

    [Fact]
    public async Task Edit_section_plans_a_new_body_under_one_heading()
    {
        using var s = new Scratch().File("a.md", "# A\n\n## Part\n\nold\n\n## Next\n\nkeep\n");
        await using var client = await Start(s);
        var plan = await Call(client, "edit_section", new { path = "a.md", heading = "Part", content = "new" });
        Assert.NotEqual(true, plan.IsError);
        Assert.Equal("# A\n\n## Part\n\nold\n\n## Next\n\nkeep\n", s.Read("a.md"));
        var applied = await Call(client, "apply_plan", new { plan = JsonNode.Parse(Text(plan)) });
        Assert.NotEqual(true, applied.IsError);
        Assert.Equal("# A\n\n## Part\n\nnew\n\n## Next\n\nkeep\n", s.Read("a.md"));
    }

    [Fact]
    public async Task A_plan_writes_nothing_and_apply_plan_writes_it_once()
    {
        using var s = Folder();
        await using var client = await Start(s);
        var before = s.State();
        var plan = await Call(client, "move", new { from = "notes/trip.md", to = "archive/trip.md" });
        Assert.NotEqual(true, plan.IsError);
        Assert.Equal(before, s.State());
        var planObject = JsonNode.Parse(Text(plan))!;
        Assert.Equal("move", planObject["ops"]![0]!["op"]!.GetValue<string>());
        Assert.Equal(plan.StructuredContent!.Value.GetRawText(), Text(plan));

        var applied = await Call(client, "apply_plan", new { plan = planObject });
        Assert.NotEqual(true, applied.IsError);
        Assert.True(s.Exists("archive/trip.md"));
        Assert.Equal("# Index\n\nSee [trip](archive/trip.md) and [[plan]].\n", s.Read("index.md"));

        var after = s.State();
        var again = await Call(client, "apply_plan", new { plan = planObject });
        Assert.True(again.IsError);
        Assert.StartsWith("stale: ", Text(again));
        Assert.Equal(after, s.State());
    }

    [Fact]
    public async Task A_tampered_plan_is_refused()
    {
        using var s = Folder();
        await using var client = await Start(s);
        var plan = JsonNode.Parse(Text(await Call(client, "move", new { from = "notes/trip.md", to = "archive/trip.md" })))!;
        plan["writes"]![0]!["content"] = "PWNED\n";
        var before = s.State();
        var r = await Call(client, "apply_plan", new { plan });
        Assert.True(r.IsError);
        Assert.Equal("refused [plan]: the plan does not match what its operations produce on this folder\n", Text(r));
        Assert.Equal(before, s.State());
    }

    [Fact]
    public async Task Refusals_and_bad_arguments_are_tool_errors_and_the_server_keeps_going()
    {
        using var s = Folder();
        await using var client = await Start(s);
        var refused = await Call(client, "delete", new { path = "plan.md" });
        Assert.True(refused.IsError);
        Assert.Equal("refused [I2] index.md:3: [[plan]] would break\n", Text(refused));
        var missing = await Call(client, "read_document");
        Assert.True(missing.IsError);
        Assert.Equal("error: missing argument: path\n", Text(missing));
        var outside = await Call(client, "read_document", new { path = "../x.md" });
        Assert.True(outside.IsError);
        Assert.StartsWith("error: ", Text(outside));
        var element = await Call(client, "merge", new { into = "index.md", from = new object[] { 1 } });
        Assert.True(element.IsError);
        Assert.Equal("error: from[0]: expected string\n", Text(element));
        var large = await Call(client, "tree", new { depth = 3000000000L });
        Assert.NotEqual(true, large.IsError);
        var huge = await Call(client, "tree", new { depth = 1e20 });
        Assert.True(huge.IsError);
        Assert.Equal("error: depth: expected integer\n", Text(huge));
        var check = await Call(client, "check");
        Assert.NotEqual(true, check.IsError);
        Assert.Equal(0, JsonNode.Parse(Text(check))!["total"]!.GetValue<int>());
    }

    [Fact]
    public async Task A_plan_starts_with_its_id_in_the_text_and_in_the_structured_content()
    {
        using var s = Folder();
        await using var client = await Start(s);
        var plan = await Call(client, "move", new { from = "plan.md", to = "p.md" });
        Assert.Single(plan.Content);
        var text = Text(plan);
        Assert.StartsWith($"{{\"plan_id\":\"{PlanId(plan)}\"", text);
        // Everything but the id is the plan as the engine makes it.
        var bare = JsonNode.Parse(text)!.AsObject();
        bare.Remove("plan_id");
        Assert.True(JsonNode.DeepEquals(new Folder(s.Root).Plan(new JsonObject { ["op"] = "move", ["from"] = "plan.md", ["to"] = "p.md" }).Value, bare));
        var applied = await Call(client, "apply_plan", new { plan = JsonNode.Parse(text) });
        Assert.NotEqual(true, applied.IsError);
        Assert.True(s.Exists("p.md"));
    }

    [Fact]
    public async Task A_large_plan_is_shown_without_its_texts_and_applied_whole()
    {
        using var s = Folder();
        for (var i = 0; i < 300; i++)
        {
            s.File($"many/note-{i}.md", $"# Note {i}\n");
        }
        await using var client = await Start(s);
        var text = "# Long\n\n" + string.Concat(Enumerable.Range(0, 400).Select(i => $"Line {i} of a long text.\n"));
        var plan = await Call(client, "add_document", new { path = "many/long.md", content = text });
        Assert.True(Text(plan).Length < 1000, Text(plan));
        var shown = JsonNode.Parse(Text(plan))!.AsObject();
        Assert.True(JsonNode.DeepEquals(JsonNode.Parse("""[{"path":"many/long.md","note":"new document, 402 lines"}]"""), shown["creates"]));
        Assert.Equal(1, (int)shown["left_out"]!["texts"]!);
        Assert.True((int)shown["left_out"]!["reads"]! >= 300);

        // What was shown is not a plan to apply; the plan kept under its id is.
        var refused = await Call(client, "apply_plan", new { plan = shown.DeepClone() });
        Assert.True(refused.IsError);
        Assert.Equal("error: this plan was shortened (left_out); give its plan_id\n", Text(refused));
        Assert.NotEqual(true, (await Call(client, "apply_plan", new { plan_id = PlanId(plan) })).IsError);
        Assert.Equal(text, s.Read("many/long.md"));
    }

    [Fact]
    public async Task The_host_limits_a_change_and_no_tool_has_an_argument_for_it()
    {
        using var s = Folder();
        await using var free = await Start(s);
        await using var held = await Start(s, "--max-touched", "1");
        foreach (var tool in await held.ListToolsAsync(cancellationToken: TestContext.Current.CancellationToken))
        {
            Assert.DoesNotContain("max_touched", tool.JsonSchema.GetRawText());
            Assert.DoesNotContain("max_bytes", tool.JsonSchema.GetRawText());
        }
        var before = s.State();
        var refused = await Call(held, "move", new { from = "plan.md", to = "p.md" });
        Assert.True(refused.IsError);
        Assert.Equal("refused [I4] p.md: would touch 2 nodes, the limit is 1\n", Text(refused));
        // A plan from elsewhere is held to it too.
        var plan = JsonNode.Parse(Text(await Call(free, "move", new { from = "plan.md", to = "p.md" })));
        Assert.Equal(Text(refused), Text(await Call(held, "apply_plan", new { plan })));
        Assert.Equal(before, s.State());
        Assert.NotEqual(true, (await Call(held, "add_document", new { path = "new.md", content = "# New\n" })).IsError);
    }

    [Fact]
    public async Task Adds_a_document_through_a_plan()
    {
        using var s = Folder();
        await using var client = await Start(s);
        var plan = await Call(client, "add_document", new { path = "notes/new.md", content = "# New\n\nSee [[trip]]." });
        Assert.NotEqual(true, plan.IsError);
        Assert.False(s.Exists("notes/new.md"));
        var applied = await Call(client, "apply_plan", new { plan = JsonNode.Parse(Text(plan)) });
        Assert.NotEqual(true, applied.IsError);
        Assert.Equal("# New\n\nSee [[trip]].\n", s.Read("notes/new.md"));
    }
}
