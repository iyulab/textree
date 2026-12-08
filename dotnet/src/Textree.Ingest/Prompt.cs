using System.Text;

namespace Textree.Ingest;

internal static class Prompt
{
    /// <summary>
    /// Adds a line ended by a line feed. <see cref="StringBuilder.AppendLine()"/> ends it the way the
    /// platform does, and a model would be asked a different question on each.
    /// </summary>
    public static StringBuilder Line(this StringBuilder text, string line = "") => text.Append(line).Append('\n');
}
