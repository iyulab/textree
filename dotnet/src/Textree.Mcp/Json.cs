using System.Globalization;
using System.Text;
using System.Text.Encodings.Web;
using System.Text.Json;
using System.Text.Json.Nodes;

namespace Textree.Mcp;

/// <summary>
/// JSON for a model to read: every character as written, escaped only where JSON asks for it. The most relaxed
/// encoder there is still writes an emoji as two six-character escapes, which makes an answer larger than the
/// engine counted.
/// </summary>
internal static class Json
{
    private static readonly JsonSerializerOptions Compact = new() { WriteIndented = false, Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping };

    public static string Write(JsonNode? value) => AsWritten((value ?? new JsonObject()).ToJsonString(Compact));

    public static string Write<T>(T value) => AsWritten(JsonSerializer.Serialize(value, Compact));

    private static string AsWritten(string json)
    {
        if (!json.Contains("\\u", StringComparison.Ordinal))
        {
            return json;
        }
        var result = new StringBuilder(json.Length);
        for (var i = 0; i < json.Length; i++)
        {
            if (json[i] != '\\')
            {
                result.Append(json[i]);
                continue;
            }
            if (Escaped(json, i) is { } c)
            {
                if (char.IsHighSurrogate(c) && Escaped(json, i + 6) is { } low && char.IsLowSurrogate(low))
                {
                    result.Append(c).Append(low);
                    i += 11;
                    continue;
                }
                if (c >= ' ' && c is not ('"' or '\\') && !char.IsSurrogate(c))
                {
                    result.Append(c);
                    i += 5;
                    continue;
                }
            }
            // Any other escape stays, both characters of it, so that `\\u` is not read as `\u`.
            result.Append(json[i]).Append(json[++i]);
        }
        return result.ToString();
    }

    /// <summary>The character a <c>\uXXXX</c> at this place stands for.</summary>
    private static char? Escaped(string json, int at) =>
        at + 6 <= json.Length && json[at] == '\\' && json[at + 1] == 'u'
            ? (char)int.Parse(json.AsSpan(at + 2, 4), NumberStyles.AllowHexSpecifier, CultureInfo.InvariantCulture)
            : null;
}
