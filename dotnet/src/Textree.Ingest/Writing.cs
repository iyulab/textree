using System.Text;
using System.Text.RegularExpressions;

namespace Textree.Ingest;

/// <summary>A line to write into a document: after one of its lines, or under a heading of its own at the end.</summary>
/// <param name="Text">One Markdown line, or a list item.</param>
/// <param name="After">The document's line it follows (from 1), or null for the end.</param>
/// <param name="Heading">A new heading to put it under, at the end.</param>
internal sealed record NewLine(string Text, int? After = null, string? Heading = null);

/// <summary>Puts lines into a document and leaves every line that is there as it is, byte for byte and in its order.</summary>
internal static partial class Writing
{
    /// <summary>The document with <paramref name="added"/> in it. The lines that were there are all there, in their order.</summary>
    public static string Insert(string document, IReadOnlyList<NewLine> added)
    {
        var eol = document.Contains("\r\n") ? "\r\n" : "\n";
        var lines = document.Split('\n').ToList();
        // What follows the last line break is no line.
        var open = lines[^1].Length > 0;
        if (!open)
        {
            lines.RemoveAt(lines.Count - 1);
        }
        var end = End(lines);
        var byPlace = new SortedDictionary<int, List<string>>();
        var headings = new List<(string Heading, List<string> Lines)>();
        var numbers = new Dictionary<int, int>();
        foreach (var line in added.Select(l => InList(lines, l, numbers, end)))
        {
            if (line.Heading is { Length: > 0 } heading)
            {
                var at = headings.FindIndex(h => string.Equals(h.Heading, heading, StringComparison.OrdinalIgnoreCase));
                if (at < 0)
                {
                    headings.Add((heading, [line.Text]));
                }
                else
                {
                    headings[at].Lines.Add(line.Text);
                }
                continue;
            }
            var place = line.After is { } after && after >= 1 && after <= lines.Count ? Place(lines, after, IsItem(line.Text) ? IndentOf(line.Text) : -1, IsRow(line.Text), end) : end;
            if (!byPlace.TryGetValue(place, out var list))
            {
                byPlace[place] = list = [];
            }
            list.Add(line.Text);
        }
        var result = new List<string>();
        void Old(int from, int to)
        {
            for (var i = from; i < to; i++)
            {
                result.Add(lines[i].TrimEnd('\r') is var bare && lines[i].EndsWith('\r') ? bare + "\r\n" : i == lines.Count - 1 && open ? lines[i] : lines[i] + "\n");
            }
        }
        void New(string text)
        {
            if (result.Count > 0 && !result[^1].EndsWith('\n'))
            {
                result[^1] += eol;
            }
            result.Add(text + eol);
        }
        void Blank()
        {
            if (result.Count > 0 && result[^1].Trim().Length > 0)
            {
                New("");
            }
        }
        // A document that keeps one entry to a line has its new ones the same way.
        var together = Enumerable.Range(1, Math.Max(0, lines.Count - 1)).Any(i => IsEntry(lines[i - 1]) && IsEntry(lines[i]) && lines[i - 1].TrimEnd().EndsWith('.'));
        var done = 0;
        foreach (var place in byPlace.Keys.Append(end).Distinct().Order())
        {
            Old(done, place);
            done = place;
            foreach (var text in byPlace.GetValueOrDefault(place) ?? [])
            {
                if (!Joins(result, text, together))
                {
                    Blank();
                }
                New(text);
            }
            if (place == end)
            {
                foreach (var (heading, under) in headings)
                {
                    Blank();
                    New("## " + heading);
                    New("");
                    for (var i = 0; i < under.Count; i++)
                    {
                        if (i > 0 && !Joins(result, under[i], together))
                        {
                            Blank();
                        }
                        New(under[i]);
                    }
                }
            }
            if (done < lines.Count && lines[done].Trim().Length > 0 && (byPlace.ContainsKey(place) || (place == end && headings.Count > 0))
                && !Joins(result, lines[done], together))
            {
                Blank();
            }
        }
        Old(done, lines.Count);
        return string.Concat(result);
    }

    /// <summary>A new document: its title, the lines under their headings, and its tags.</summary>
    public static string Document(string title, IReadOnlyList<NewLine> added, IReadOnlyList<string> tags)
    {
        var text = Insert($"# {title}\n", added.Select(a => a with { After = null }).ToList());
        return tags.Count == 0 ? text : text + "\n" + string.Join(' ', tags.Select(t => "#" + t)) + "\n";
    }

    /// <summary>
    /// A new item as the list it goes to has them: with the list's own mark, and in a numbered list at its end with the
    /// next number, since the numbers that are there stay. An item without a number goes under a numbered list.
    /// </summary>
    private static NewLine InList(List<string> lines, NewLine line, Dictionary<int, int> numbers, int end)
    {
        if (!IsItem(line.Text) && !(line.After is { } a && a >= 1 && a <= lines.Count && IsItem(lines[a - 1])) || IsRow(line.Text))
        {
            return line;
        }
        var body = Item().Replace(line.Text, "");
        var bullet = lines.Select(l => Bullet().Match(l)).FirstOrDefault(m => m.Success)?.Groups["mark"].Value ?? "-";
        var plain = IsItem(line.Text) ? line with { Text = $"{bullet} {body}" } : line;
        if (line.Heading is { Length: > 0 })
        {
            return plain;
        }
        var at = line.After is { } after && after >= 1 && after <= lines.Count ? after : end;
        if (at < 1 || Ordered().Match(lines[at - 1]) is not { Success: true } first)
        {
            return plain;
        }
        var last = int.Parse(first.Groups["n"].Value, System.Globalization.CultureInfo.InvariantCulture);
        while (at < end && lines[at].Trim().Length > 0)
        {
            if (Ordered().Match(lines[at]) is { Success: true } next && next.Groups["indent"].Value == first.Groups["indent"].Value)
            {
                last = int.Parse(next.Groups["n"].Value, System.Globalization.CultureInfo.InvariantCulture);
            }
            else if (IsItem(lines[at]) && lines[at].TrimStart().Length == lines[at].Length || Paragraphs.HeadingLevel(lines[at]) > 0)
            {
                break;
            }
            at++;
        }
        if (Bullet().IsMatch(line.Text))
        {
            return plain with { After = at };
        }
        numbers[at] = numbers.GetValueOrDefault(at, last) + 1;
        return line with { Text = $"{first.Groups["indent"].Value}{numbers[at]}{first.Groups["dot"].Value} {body}", After = at };
    }

    /// <summary>
    /// Where a line put after line <paramref name="after"/> (from 1) goes: past the item or paragraph that line is in, never
    /// past the end. <paramref name="indent"/> is how far a new item is set in, -1 for what is none: it goes past the items
    /// under the one before it, which would else be under the new one.
    /// </summary>
    private static int Place(List<string> lines, int after, int indent, bool row, int end)
    {
        var at = after;
        if (Paragraphs.HeadingLevel(lines[after - 1]) == 0 && lines[after - 1].Trim().Length > 0)
        {
            // The rest of the paragraph, or of the item: up to the next blank line, or the next item when it is one too.
            while (at < lines.Count && lines[at].Trim().Length > 0 && Paragraphs.HeadingLevel(lines[at]) == 0
                && !(indent >= 0 && IsItem(lines[at]) && IndentOf(lines[at]) <= indent) && !(row && IsRow(lines[at])))
            {
                at++;
            }
        }
        else
        {
            while (at < lines.Count && lines[at].Trim().Length == 0)
            {
                at++;
            }
        }
        return Math.Min(at, end);
    }

    private static int IndentOf(string line) => line.Length - line.TrimStart().Length;

    /// <summary>The end of what a document says: before the blank lines and the line of tags it closes with.</summary>
    private static int End(List<string> lines)
    {
        var at = lines.Count;
        while (at > 0 && (lines[at - 1].Trim().Length == 0 || TagLine().IsMatch(lines[at - 1])))
        {
            at--;
        }
        // Only blank lines after the text: they stay after it.
        return at;
    }

    private static bool IsEntry(string line) => line.Trim().Length > 0 && !IsItem(line) && !IsRow(line) && Paragraphs.HeadingLevel(line) == 0 && !TagLine().IsMatch(line);

    public static bool IsItem(string line) => Item().IsMatch(line);

    /// <summary>A list item or a table row: a line that stands by itself.</summary>
    public static bool IsLineOfItsOwn(string line) => IsItem(line) || IsRow(line);

    private static bool IsRow(string line) => line.TrimStart().StartsWith('|');

    /// <summary>Whether <paramref name="next"/> goes right under the last of <paramref name="lines"/>, without a blank line between.</summary>
    private static bool Joins(List<string> lines, string next, bool together)
    {
        if (lines.Count == 0 || lines[^1].Trim().Length == 0)
        {
            return true;
        }
        var last = lines[^1];
        if (Paragraphs.HeadingLevel(last.TrimEnd()) > 0)
        {
            return together;
        }
        if (IsItem(next))
        {
            return IsItemPart(lines, lines.Count - 1);
        }
        return IsRow(next) ? IsRow(last) : together && !IsRow(last) && !IsItemPart(lines, lines.Count - 1);
    }

    private static bool IsItemPart(List<string> lines, int at)
    {
        while (at >= 0 && lines[at].Trim().Length > 0)
        {
            if (IsItem(lines[at]))
            {
                return true;
            }
            at--;
        }
        return false;
    }

    [GeneratedRegex(@"^\s*(?:[-*+]|\d+[.)])\s")]
    private static partial Regex Item();

    [GeneratedRegex(@"^\s*(?<mark>[-*+])\s")]
    private static partial Regex Bullet();

    [GeneratedRegex(@"^(?<indent>\s*)(?<n>\d{1,6})(?<dot>[.)])\s")]
    private static partial Regex Ordered();

    [GeneratedRegex(@"^\s*(?:#[^\s#]+\s*)+$")]
    private static partial Regex TagLine();
}
