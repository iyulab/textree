using Xunit;

namespace Textree.Ingest.Tests;

/// <summary>Lines made of a note's own words: its pieces stand as they are, with the name of what they are about.</summary>
public sealed class CopyingTests
{
    private static List<Copying.Piece> Cut(string note) => Copying.Cut(note.Split('\n').Select((l, i) => (i + 1, l)));

    [Fact]
    public void A_note_is_cut_where_a_sentence_ends()
    {
        var pieces = Cut("delta no. 6 pulls to the left. finished it 8 September\n- 2.5 kg, at most!! maybe?? no idea");
        Assert.Equal(["1a delta no. 6 pulls to the left.", "1b finished it 8 September", "2a 2.5 kg, at most!!", "2b maybe??", "2c no idea"], pieces.Select(p => $"{p.Name} {p.Text}"));
        Assert.Equal(["Kim", "Lee"], Cut("Kim: boat?\nLee: only one").Select(p => p.Speaker));
        // One line with a colon is no chat.
        Assert.Equal("", Cut("Paint: two coats\nthe door sticks\nthe roof leaks")[0].Speaker);
    }

    [Theory]
    // What it is about stands in front, unless the words have it.
    [InlineData("dont run it till fri, glue", "big pump", "Big pump: Don't run it till fri, glue")]
    [InlineData("the big pump leaks", "Big pump", "The big pump leaks")]
    [InlineData("휜 건지 닳은 건지는 열어봐야 앎", "추시계", "추시계: 휜 건지 닳은 건지는 열어봐야 앎")]
    // Noise goes, the words stay.
    [InlineData("oh and small delta goes up to 27.50!!", "", "Small delta goes up to 27.50!")]
    [InlineData("i think its the CX9 lol", "", "I think its the CX9")]
    [InlineData("냉장고 9도야 ㅠㅠ", "", "냉장고 9도야")]
    [InlineData("not sure!! wants to measure it", "Brake rope", "Brake rope: Not sure! Wants to measure it")]
    // A line that begins with the name does not say it twice.
    [InlineData("small delta goes up to 27.50", "Small delta price", "Small delta goes up to 27.50")]
    [InlineData("put a longer tail on no. 6", "Delta no. 6", "Delta no. 6: Put a longer tail on no. 6")]
    public void A_line_is_the_words_of_the_note(string note, string about, string expected) => Assert.Equal(expected, Copying.Line(Cut(note), about));

    [Theory]
    [InlineData("Delta no. 6", "Delta no. 6")]
    [InlineData("3번 호흡기", "3번 호흡기")]
    [InlineData("may: delta", "delta")]
    // No day, no amount, no doubt, nothing unheard of, no sentence.
    [InlineData("7 May", "")]
    [InlineData("May 7", "")]
    [InlineData("44 delta", "")]
    [InlineData("maybe delta", "")]
    [InlineData("harbour", "")]
    [InlineData("delta no. 6 delta no. 6 delta no. 6", "")]
    public void Only_a_name_that_is_known_is_put_in_front(string about, string expected) =>
        Assert.Equal(expected, Copying.About(about, w => "delta no 6 may 7 44 maybe 3번 호흡기".Split(' ').Contains(w.ToLowerInvariant())));

    [Fact]
    public void A_name_given_for_several_lines_stands_where_it_fits()
    {
        Assert.Equal("The pool wall is peeling", Copying.Line(Cut("the pool wall is peeling"), "Bath tiles", shared: true));
        Assert.Equal("Bath tiles: First of all clean every tile", Copying.Line(Cut("first of all clean every tile"), "Bath tiles", shared: true));
    }

    [Fact]
    public void A_question_stays_with_its_answer_and_an_ok_with_what_it_settles()
    {
        var lines = Copying.Parted(Cut("Kim: boat for October?\nLee: only one, we are nine\nKim: ok good\nLee: i will ask the captain about it"));
        Assert.Equal(["Boat for October? Only one, we are nine. Good", "Lee: I will ask the captain about it"], lines.Select(l => Copying.Line(l, "")));
        Assert.Equal("Who reads the label? Lee: Will look tuesday", Copying.Line(Cut("Kim: who reads the label?\nLee: will look tuesday"), ""));
        Assert.Equal("도윤: 날짜는. 세아: 둘째 주 토요일", Copying.Line(Cut("도윤: 날짜는\n세아: 둘째 주 토요일"), ""));
        Assert.Equal(2, Copying.Parted(Cut("the roof leaks at the back\nthe door sticks in the rain")).Count);
    }
}
