using System.Runtime.InteropServices;

namespace Textree;

internal static partial class Native
{
    private const string Library = "textree_ffi";

    [LibraryImport(Library, EntryPoint = "textree_call")]
    private static partial IntPtr TextreeCall(IntPtr request);

    [LibraryImport(Library, EntryPoint = "textree_free")]
    private static partial void TextreeFree(IntPtr response);

    public static string Call(string request)
    {
        var input = Marshal.StringToCoTaskMemUTF8(request);
        try
        {
            var output = TextreeCall(input);
            if (output == IntPtr.Zero)
            {
                return """{"ok":false,"error":{"kind":"failed","message":"error: no response\n"}}""";
            }
            try
            {
                return Marshal.PtrToStringUTF8(output) ?? "";
            }
            finally
            {
                TextreeFree(output);
            }
        }
        finally
        {
            Marshal.FreeCoTaskMem(input);
        }
    }
}
