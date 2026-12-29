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
    // Four, not yes; a well, and what is fine to do.
    [InlineData("네 시 반에 다시 옴", "", "네 시 반에 다시 옴")]
    [InlineData("네, 다시 옴", "", "다시 옴")]
    [InlineData("well water is brown", "", "Well water is brown")]
    [InlineData("ok to paint on friday", "", "Ok to paint on friday")]
    // A line that begins with the name does not say it twice.
    [InlineData("small delta goes up to 27.50", "Small delta price", "Small delta goes up to 27.50")]
    [InlineData("put a longer tail on no. 6", "Delta no. 6", "Delta no. 6: Put a longer tail on no. 6")]
    // "Thickness" is what the line says of something else than the cover.
    [InlineData("the black was too thick i think?", "Almanac cover thickness", "Almanac cover: The black was too thick I think?")]
    [InlineData("6 pulls to the left", "Delta no. 6", "Delta no. 6: 6 pulls to the left")]
    public void A_line_is_the_words_of_the_note(string note, string about, string expected) => Assert.Equal(expected, Copying.Line(Cut(note), about));

    [Theory]
    [InlineData("Delta no. 6", "Delta no. 6")]
    [InlineData("3번 호흡기", "3번 호흡기")]
    [InlineData("may: delta", "delta")]
    // Whose it is stays when the rest is a word nobody used.
    [InlineData("Delta's requirement", "Delta")]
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
        // "I" is the one who speaks, also when the sentence before it is theirs and needs nobody.
        Assert.Equal("Fuses are 3.60. Kim: I read the label before I order. Lee: Will look tuesday", Copying.Line(Cut("Kim: fuses are 3.60. i read the label before i order\nLee: will look tuesday"), ""));
        Assert.Equal("도윤: 날짜는. 세아: 둘째 주 토요일", Copying.Line(Cut("도윤: 날짜는\n세아: 둘째 주 토요일"), ""));
        Assert.Equal("보람: 아이용으로 하면 되나요? 지안: 네, 방울은 빼달래요", Copying.Line(Cut("보람: 아이용으로 하면 되나요?\n지안: 네 방울은 빼달래요"), ""));
        Assert.Equal("보람: 아이용으로 하면 되나요. 지안: 네, 방울은 빼달래요", Copying.Line(Cut("보람: 아이용으로 하면 되나요\n지안: 네 방울은 빼달래요"), ""));
        // Nobody is taken for the one who spoke before.
        Assert.Equal("Jo: Ran the backup, down to 64. Ravi: Do we want a bigger volume", Copying.Line(Cut("Jo: ran the backup, down to 64\nRavi: nice. do we want a bigger volume"), ""));
        // A bare "yes" is the answer, and who did something is told when the words do not say it.
        Assert.Equal("도윤: 예약 두 건 들어왔나요? 세아: 네", Copying.Line(Cut("도윤: 예약 두 건 들어왔나요?\n세아: 네"), ""));
        Assert.Equal("Is it for the tea set? Yes", Copying.Line(Cut("Kim: is it for the tea set?\nLee: yep"), ""));
        Assert.Equal("Lee: Swapped the rota with Ann", Copying.Line(Cut("Lee: swapped the rota with Ann"), ""));
        Assert.Equal("Nothing is broken", Copying.Line(Cut("Lee: nothing is broken"), ""));
        // A line that turns to another matter is two, and the first half goes with what it answers.
        Assert.Equal(["Whose shoes are those? Kim: mine.", "Can we stop doing one hour for beginners"],
            Copying.Parted(Cut("Lee: whose shoes are those?\nKim: mine lol. also can we stop doing one hour for beginners")).Select(l => Copying.Line(l, "")));
        Assert.Equal(["Bring a towel. Not the white one.", "The tap drips"], Copying.Parted(Cut("bring a towel. not the white one. btw the tap drips")).Select(l => Copying.Line(l, "")));
        Assert.Equal(2, Copying.Parted(Cut("the roof leaks at the back\nthe door sticks in the rain")).Count);
    }
}
