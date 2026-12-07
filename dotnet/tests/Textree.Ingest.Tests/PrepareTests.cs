using System.Text.Json.Nodes;
using Textree.Ingest;
using Xunit;

namespace Textree.Ingest.Tests;

/// <summary>
/// An agent reads <c>prepare</c> and an application calls the ingester: both must say the same about
/// which paragraphs are already there. One difference is meant: the ingester also takes a paragraph for present when
/// its words are only a heading somewhere, and <c>prepare</c> does not, so headings are left out here.
/// </summary>
public sealed class PrepareTests
{
    private const int Room = 200_000;

    private static string Data()
    {
        for (var dir = new DirectoryInfo(AppContext.BaseDirectory); dir is not null; dir = dir.Parent)
        {
            var candidate = Path.Combine(dir.FullName, "tests", "data", "ingest");
            if (Directory.Exists(Path.Combine(candidate, "texts")))
            {
                return candidate;
            }
        }
        throw new DirectoryNotFoundException("tests/data/ingest");
    }

    public static TheoryData<string> Trees() =>
        new(Directory.GetDirectories(Data(), "tree*").Select(d => Path.GetFileName(d)!).Order(StringComparer.Ordinal));

    private static string[] Documents(string root) =>
        Directory.GetFiles(root, "*.md", SearchOption.AllDirectories).Order(StringComparer.Ordinal).ToArray();

    /// <summary>The paragraphs <c>prepare</c> counts: no headings, no front matter, no rules.</summary>
    private static List<string> Counted(string text) =>
        Paragraphs.Split(text).Where(p => Paragraphs.HeadingLevel(p) == 0 && p.Trim().Trim('-', '*', '_', ' ').Length > 0).ToList();

    private static HashSet<int> Present(Folder folder, string text)
    {
        var result = folder.Prepare(text, Room);
        Assert.Null(result.Error);
        Assert.Null(result.Value!["known_left"]);
        return result.Value["known"]!.AsArray()
            .Where(k => k!["standing"]!.GetValue<string>() == "present")
            .Select(k => k!["paragraph"]!.GetValue<int>())
            .ToHashSet();
    }

    [Theory]
    [MemberData(nameof(Trees))]
    public void Present_is_what_the_ingester_leaves_out(string tree)
    {
        var root = Path.Combine(Data(), tree);
        var folder = new Folder(root);
        var keys = Documents(root)
            .SelectMany(d => Paragraphs.Split(File.ReadAllText(d)).Where(p => Paragraphs.HeadingLevel(p) == 0).Select(Paragraphs.Key))
            .ToHashSet();
        var texts = Directory.GetFiles(Path.Combine(Data(), "texts"), "*.md").Concat(Documents(root)).ToList();
        var compared = 0;
        foreach (var file in texts)
        {
            var text = File.ReadAllText(file);
            if (text.TrimStart('﻿').StartsWith("---"))
            {
                continue;
            }
            var counted = Counted(text);
            if (counted.Count == 0)
            {
                continue;
            }
            var expected = Enumerable.Range(1, counted.Count).Where(n => keys.Contains(Paragraphs.Key(counted[n - 1])));
            Assert.Equal(expected, Present(folder, text).Order());
            compared += counted.Count;
        }
        Assert.True(compared > 20, $"{compared} paragraphs compared");
    }

    [Theory]
    [MemberData(nameof(Trees))]
    public void A_paragraph_that_differs_in_one_word_is_never_present(string tree)
    {
        var root = Path.Combine(Data(), tree);
        var folder = new Folder(root);
        var changed = Documents(root)
            .SelectMany(d => Counted(File.ReadAllText(d)))
            .Where(p => !p.Contains("```") && !p.StartsWith("---"))
            .Select(p => p.Split(' '))
            .Where(words => words.Length > 3)
            .Select(words => string.Join(' ', words.Select((w, i) => i == words.Length / 2 ? "7431" : w)))
            .ToList();
        Assert.NotEmpty(changed);
        Assert.Empty(Present(folder, string.Join("\n\n", changed)));
    }
}
