using System.Text.RegularExpressions;

namespace Textree.Ingest;

/// <summary>
/// Lines made of a note's own words. The note is cut into pieces, the model says which of them make a line and what the line
/// is about, and the line is those pieces with that name in front. It cannot say what the note does not, but for a wrong name.
/// </summary>
internal static partial class Copying
{
    /// <summary>A sentence of the note: "3b" is the second one of line 3. <paramref name="Speaker"/> is who says it in a chat.
    /// <paramref name="Turn"/> counts how often the line has turned to another matter before it ("also …").</summary>
    internal sealed record Piece(int Line, int At, string Text, string Speaker, int Turn = 0)
    {
        /// <summary>Whether it is on the same line and about the same matter.</summary>
        public bool GoesOnWith(Piece other) => Line == other.Line && Turn == other.Turn;

        public string Name => Line.ToString(System.Globalization.CultureInfo.InvariantCulture) + (char)('a' + Math.Min(At, 25));

        /// <summary>Whether somebody asks this, rather than being unsure of it.</summary>
        public bool Asks => Speaker.Length > 0 && (Text.EndsWith('?') || Asking().IsMatch(Text)) && !Ingester.IsUnsure(Text);

        /// <summary>Whether it cannot be told from the words who does or thinks it.</summary>
        internal bool NeedsSpeaker => Speaker.Length > 0 && (FirstPerson().IsMatch(Clean(Text)) || Doing().IsMatch(Clean(Text)) || Text.Any(c => c is >= '\uAC00' and <= '\uD7A3'));

        /// <summary>A word or two of a chat, which say something only after what comes before them.</summary>
        public bool Answers => Speaker.Length > 0 && Says(Text) < 3;
    }

    /// <summary>The most words the name of what a line is about may have.</summary>
    private const int LongestName = 6;

    /// <summary>The note in pieces. A name in front of most lines is who speaks in a chat.</summary>
    internal static List<Piece> Cut(IEnumerable<(int Number, string Text)> lines)
    {
        var all = lines.ToList();
        var chat = all.Count(l => Speaking().IsMatch(l.Text)) * 3 >= all.Count * 2;
        var pieces = new List<Piece>();
        foreach (var (number, line) in all)
        {
            var who = chat ? Speaking().Match(line) : Match.Empty;
            var text = who.Success ? line[who.Length..] : Bullet().Replace(line, "");
            var (from, at, turn) = (0, 0, 0);
            foreach (var end in Ends().Matches(text).Select(m => m.Index + m.Length).Append(text.Length))
            {
                if (text[from..end].Trim() is var piece && piece.Any(char.IsLetterOrDigit))
                {
                    turn += at > 0 && Turning().IsMatch(piece) ? 1 : 0;
                    pieces.Add(new Piece(number, at++, piece, who.Groups["who"].Value, turn));
                }
                from = end;
            }
        }
        return pieces;
    }

    /// <summary>
    /// The pieces the model put together as the lines they become: a question stays with its answer and a word of
    /// agreement with what it agrees to, and so do up to three lines of a chat; else each line of the note is one.
    /// </summary>
    internal static List<List<Piece>> Parted(IEnumerable<Piece> pieces)
    {
        var lines = new List<List<Piece>>();
        var all = pieces.ToList();
        if (all.Count > 0 && all.All(p => p.Speaker.Length > 0) && all.All(p => p.Turn == all[0].Turn || p.Line != all[0].Line) && all.All(p => p.Turn == 0 || p.Line == all[0].Line) && all.Max(p => p.Line) - all.Min(p => p.Line) < 3)
        {
            return [[.. all.OrderBy(p => p.Line).ThenBy(p => p.At)]];
        }
        foreach (var piece in all.OrderBy(p => p.Line).ThenBy(p => p.At))
        {
            if (lines.Count > 0 && (lines[^1][^1].GoesOnWith(piece) || (lines[^1][^1].Line != piece.Line && (lines[^1][^1].Asks || piece.Answers))))
            {
                lines[^1].Add(piece);
            }
            else
            {
                lines.Add([piece]);
            }
        }
        return lines;
    }

    /// <summary>
    /// The line the pieces make, with what it is about in front where they do not have the name. <paramref name="shared"/>:
    /// the name was given for other lines too.
    /// </summary>
    internal static string Line(IReadOnlyList<Piece> pieces, string about, bool shared = false)
    {
        // Who speaks matters where a sentence says "I", or has nobody at all, as Korean ones mostly do.
        var one = pieces.Select(p => p.Speaker).Distinct().Count() == 1;
        var who = one && pieces.Any(p => p.NeedsSpeaker) ? pieces[0].Speaker : "";
        var (text, last) = ("", "");
        Piece? before = null;
        foreach (var piece in pieces)
        {
            var next = Clean(piece.Text);
            if (before is { Asks: true } && Yes().IsMatch(piece.Text) && !Yes().IsMatch(next))
            {
                // A "yes" to a question is an answer, not noise.
                next = (piece.Text.Any(c => c is >= '\u3131' and <= '\uD7A3') ? "네" : "Yes") + (next.Length > 0 ? ", " + next : "");
            }
            else if (before is { Asks: true })
            {
                next = Four().Replace(next, "네, ");
            }
            before = piece;
            if (next.Length == 0)
            {
                continue;
            }
            // After words with a name in front, those of somebody else have theirs.
            if (!one && piece.Speaker != last && (piece.NeedsSpeaker || last.Length > 0))
            {
                next = $"{piece.Speaker}: {next}";
                last = piece.Speaker;
            }
            text += text.Length == 0 ? next : (".!?…".Contains(text[^1]) ? " " : ". ") + next;
        }
        if (text.Length == 0)
        {
            return "";
        }
        var there = Starts(text);
        // "Cover thickness" in front of "the black was too thick" makes one thing's trouble the other's: the last word is only what the line says.
        while (about.LastIndexOf(' ') is > 0 and var cut && Regex.IsMatch(about, "(?:ness|ment|tion|ity)$", RegexOptions.IgnoreCase) && Starts(about[cut..]) is [var made] && there.Contains(made) && !Regex.IsMatch(text, $@"\b{Regex.Escape(about[(cut + 1)..])}\b", RegexOptions.IgnoreCase))
        {
            about = about[..cut].TrimEnd();
        }
        var named = Starts(about).ToHashSet(StringComparer.Ordinal);
        var has = named.Count(there.Contains);
        // A line that begins with the name, or that was put with others and has nothing of theirs, goes without it.
        if (named.Count == 0 || has == named.Count || (has * 2 >= named.Count && there.Take(3).Any(named.Contains)) || (shared && has == 0))
        {
            return Capital(who.Length > 0 ? $"{who}: {text}" : text);
        }
        return Capital(about) + (who.Length > 0 ? $" ({who}): " : ": ") + text;
    }

    /// <summary>
    /// What a line is said to be about, when that can stand in front of it: a short name whose words <paramref name="known"/>
    /// has seen in the note or the folder, without a day or an amount. Else nothing.
    /// </summary>
    internal static string About(string name, Func<string, bool> known)
    {
        name = name[(name.LastIndexOf(": ", StringComparison.Ordinal) + 1)..].Trim().Trim('"', '«', '»', '.', ':', '[', ']').Trim();
        var words = Token().Matches(name).Select(m => m.Value).ToList();
        // "Bashir's requirement", with a word nobody used: the name in it still tells whose it is.
        if (words.Count > 1 && Named().Match(name) is { Success: true } named && known(named.Groups["name"].Value) && !words.Skip(1).All(w => Idle.Contains(w.ToLowerInvariant()) || known(w)))
        {
            return named.Groups["name"].Value;
        }
        if (words.Count is 0 or > LongestName || Ingester.IsUnsure(name) || !words.All(w => Idle.Contains(w.ToLowerInvariant()) || known(w)))
        {
            return "";
        }
        for (var i = 0; i < words.Count; i++)
        {
            // A number is part of a name ("no. 6", «3번»), not a day or an amount.
            if (Counted().IsMatch(words[i]) || (words[i].All(c => !char.IsLetter(c)) && (i == 0 || Month().IsMatch(words[i - 1]) || (i + 1 < words.Count && Month().IsMatch(words[i + 1])))))
            {
                return "";
            }
        }
        return name;
    }

    /// <summary>How many words of a text say something.</summary>
    internal static int Says(string text) => Token().Matches(text).Count(m => !Idle.Contains(m.Value.ToLowerInvariant()));

    /// <summary>A piece without the noise of a chat, spelled as a document spells it.</summary>
    internal static string Clean(string text)
    {
        text = Noise().Replace(text, "");
        text = Shout().Replace(text, m => m.Value.Contains('?') ? "?" : m.Value.StartsWith(';') ? "." : "!");
        text = Opening().Replace(text, "");
        text = IllDo().Replace(text, "I'll");
        text = Short().Replace(text, m => m.Value.Length == 1 ? "I" : m.Value[..^1] is var stem && Spelled.TryGetValue(m.Value.ToLowerInvariant(), out var full) ? full : m.Value);
        text = Spaces().Replace(Loose().Replace(text, "$1"), " ").Trim().TrimStart(',', ';', '.', ':', ' ', '…').TrimEnd(',', ';', ':', ' ', '-', '—');
        return text.Any(char.IsLetterOrDigit) ? Capital(text) : "";
    }

    private static string Capital(string text) =>
        text.Length > 1 && char.IsLower(text[0]) && !text[..(text.IndexOf(' ') is > 0 and var end ? end : text.Length)].Any(c => c is '.' or '/' or '_' || char.IsUpper(c)) ? char.ToUpperInvariant(text[0]) + text[1..] : text;

    /// <summary>How the words of a text start, less those that say nothing.</summary>
    internal static List<string> Starts(string text) =>
        Token().Matches(text.ToLowerInvariant()).Select(m => m.Value).Where(w => !Idle.Contains(w)).Select(w => Ingester.Start(w)).Distinct().ToList();

    /// <summary>What a sentence opens with when it turns to another matter.</summary>
    [GeneratedRegex(@"^\W*(?:(?:oh|ok|and|아|오)[\s,]+)*(?:also|btw|by the way|(?:an)?other thing|아 그리고|그리고 참|참|그건 그렇고)(?![\p{L}\p{N}])", RegexOptions.IgnoreCase)]
    private static partial Regex Turning();

    /// <summary>Words that say nothing by themselves.</summary>
    private static readonly HashSet<string> Idle = [.. """
        a an the of for at in on to and or but so is are was were be it its it's this that these those them they there here he she his her him i i'm me my we us our you your
        oh ok okay also btw lol haha well yes yep yeah please pls thanks hi hey anyway omg then
        아 어 음 네 넵 응 ㅇㅇ ㅇㅋ 오 헐 참 좀 굿 그럼 그리고 근데 그 이 저 거 그건 그거 그것 그게 의 및
        """.Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries)];

    private static readonly Dictionary<string, string> Spelled = """
        dont don't|doesnt doesn't|didnt didn't|wont won't|cant can't|couldnt couldn't|wouldnt wouldn't|shouldnt shouldn't|isnt isn't|arent aren't|wasnt wasn't|werent weren't
        havent haven't|hasnt hasn't|hadnt hadn't|thats that's|theres there's|whats what's|shes she's|hes he's|theyre they're|youre you're|im I'm|ive I've|cos because|thru through
        """.Split(['|', '\n'], StringSplitOptions.RemoveEmptyEntries).Select(p => p.Trim().Split(' ')).ToDictionary(p => p[0], p => p[1]);

    [GeneratedRegex(@"[\p{L}\p{N}]+(?:[.,:'’/-][\p{L}\p{N}]+)*")]
    private static partial Regex Token();

    [GeneratedRegex(@"^\s*(?:\[[^\]]*\]\s*)?(?<who>[\p{L}\p{N}]+(?: [\p{L}\p{N}]+)?)\s?:\s")]
    private static partial Regex Speaking();

    [GeneratedRegex(@"^(?<name>\p{Lu}\p{L}+)['’]s ")]
    private static partial Regex Named();

    [GeneratedRegex(@"^\s*(?:[-*+·•]\s+|(?:→|->|=>)\s*|\d{1,2}[.)]\s+)?")]
    private static partial Regex Bullet();

    /// <summary>Where a sentence ends. "no. 6" does not end one, nor does what a small word follows.</summary>
    [GeneratedRegex(@"(?<!(?:^|[^\p{L}])(?:no|nr|dr|mr|mrs|ms|st|vs|approx|e\.g|i\.e))(?:[.!?…]+|;;+)(?=\s)(?!\s+\d+\s*(?:$|[.]))|(?:ㅠ+|ㅋㅋ+)(?=\s)", RegexOptions.IgnoreCase)]
    private static partial Regex Ends();

    /// <summary>A question that a chat has without its mark.</summary>
    [GeneratedRegex(@"^(?:(?:(?:and|but|so|or|ok|hey|oh|well|also) )?(?:did|does|do|has|have|is|are|can|could|will|would)|(?:\w+ )?(?:who|whose|what|when|where|why|how|from when|from where)) (?:i|you|he|she|it|we|they|the|there|many|much|long|about)\b|\b(?:when|where|who|how many|how much)$|^\S+(?: \S+)?(?:은|는)$|(?:(?<=\p{L})[나가]요|까요|죠|는가|할까|될까)\W*$", RegexOptions.IgnoreCase)]
    private static partial Regex Asking();

    [GeneratedRegex(@"[ㅋㅎㅠㅜㅇ]{2,}|(?<![\p{L}\p{N}])[ㅋㅎㅠㅜ](?![\p{L}\p{N}])|(?<![\p{L}\p{N}])(?:lol|haha|btw|pls|omg)(?![\p{L}\p{N}])", RegexOptions.IgnoreCase)]
    private static partial Regex Noise();

    /// <summary>The words a chatty sentence opens with before it says anything; those that can be more than that only with a comma or a stop after them.</summary>
    [GeneratedRegex(@"^\W*(?:(?:oh|ok(?:ay)?(?! (?:to|with|for|by|on|if|as|from|until)\b)|anyway|hey|ye+s+|yeah|yep|and|also|omg|아|헐|응|그리고|근데)(?:[\s,.!]+|$)|(?:nice|cool|great|k|ugh|haha|wow|well|엥|헉|어|굿|네|참|오)(?:[,.!?]+\s*|$))+", RegexOptions.IgnoreCase)]
    private static partial Regex Opening();

    [GeneratedRegex(@"(?<![\p{L}\p{N}'’])(?:i(?=['’ ])|dont|doesnt|didnt|wont|cant|couldnt|wouldnt|shouldnt|isnt|arent|wasnt|werent|havent|hasnt|hadnt|thats|theres|whats|shes|hes|theyre|youre|im|ive|cos|thru)(?![\p{L}\p{N}])")]
    private static partial Regex Short();

    [GeneratedRegex(@"(?<![\p{L}\p{N}])(?:I|I'm|I'll|I've|my|me|mine|나|나는|내가|저는|제가|제)(?![\p{L}\p{N}])|^(?:Will|Have|Haven't|Can't|Won't|Forgot) ", RegexOptions.IgnoreCase)]
    private static partial Regex FirstPerson();

    /// <summary>A sentence that starts with what somebody does or did, and does not say who.</summary>
    [GeneratedRegex(@"^(?!(?:nothing|something|anything|everything|morning|evening|during|according|spring|string)\b)(?:[a-z]{2,}(?:ing|[^e\W]ed)|will|have|had|haven't|didn't|got|ran|put|took|went|made|found|told|asked|left|saw|did|brought|bought|sent|gave|rang|wrote|paid|cut|lost)\b(?! (?:is|are|was|were)\b)", RegexOptions.IgnoreCase)]
    private static partial Regex Doing();

    [GeneratedRegex(@"^\W*(?:ye+s+|yeah|yep|yup|ok|okay|sure|네+|넵|넹|응+|ㅇㅇ|ㅇㅋ|ㄴㅔ)(?![\p{L}\p{N}])", RegexOptions.IgnoreCase)]
    private static partial Regex Yes();

    /// <summary>«네» that answers, and does not count what comes after it.</summary>
    [GeneratedRegex(@"^네 (?!(?:시|시간|개|명|장|번|대|병|권|마리|군데|곳|가지|달|살|칸|줄|분|사람|쪽|판|통|자루|켤레|배|해)(?!\p{L}{3}))")]
    private static partial Regex Four();

    /// <summary>"ill just send it": will, not sick.</summary>
    [GeneratedRegex(@"(?:(?<=^|[.,!?;] ?)ill|(?<![\p{L}\p{N}])ill(?= (?:just|be|do|send|ask|get|go|take|bring|call|check|make|look)\b))(?![\p{L}\p{N}'’])")]
    private static partial Regex IllDo();

    [GeneratedRegex(@"[!?]{2,};*|;;+")]
    private static partial Regex Shout();

    [GeneratedRegex(@"\s+([,.!?;:])(?=\s|$)")]
    private static partial Regex Loose();

    [GeneratedRegex(@"\s{2,}")]
    private static partial Regex Spaces();

    [GeneratedRegex(@"^(?:jan|feb|mar|apr|may|june?|july?|aug|sep|oct|nov|dec)(?:[a-z]*)$|월$", RegexOptions.IgnoreCase)]
    private static partial Regex Month();

    /// <summary>A number with what it counts, or a day.</summary>
    [GeneratedRegex(@"^\d[\d.,:]*(?:st|nd|rd|th|kg|g|mm|cm|m|km|월|일|년|시|분|개|장|명|원|도|자루|송이|발)\p{L}{0,2}$", RegexOptions.IgnoreCase)]
    private static partial Regex Counted();
}
