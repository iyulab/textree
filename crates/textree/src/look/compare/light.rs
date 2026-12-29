//! Words that say little by themselves: they are neither looked for nor counted.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

/// English words, folded. Units are said by their numbers, and that something is not known, or was
/// said or decided by someone, is not a thing said of it.
const ENGLISH: &str = "
    didn haven hasn hadn wouldn couldn shouldn aren won weren honestly suppose whoever
    a about above according after again against agreed all almost also am an and another any
    anyone anything anyway are aren as ask asked asks at back be because been before being btw
    but by came can cannot certain clear come comes could day days decided did do does doesn don
    each either ever every everybody everyone everything few final fine for from get gets give
    given gives go goes going gone gonna good got guess had haha has have he her here him his
    hour hours how hr hrs idea idk if in instead into is isn it its just keep keeps kept knew
    know known knows leave leaves left let lets like ll lol look looking looks made make makes
    many may maybe me might min mine mins minute minutes month months more most mtg much must my
    never no nobody not note notes nothing now number of off oh ok okay on one ones or other
    others our out over per perhaps place please pls possibly probably put puts re really s said
    say says sec second seconds secs see seem seems seen settled she should since so some
    somebody someone something still stuff such sure t take taken takes tell than that the their
    them then there these they thing things think this those though to told too took toward
    towards uncertain unclear unknown unsure until up us use used using ve very want wanted
    wants was wasn way we week weeks well went were what when where whether which while who will
    with without wk won work working works would yeah year years yes yet you your yours yr yrs
    actually added almost along alone already always answer apart around available away back bad became become better big bit bring brings brought called calls carry case change changed changes clearly close completely current currently date dates definitely different doing done down during early else end ended ends enough even exactly expect expected expects fact far fewer find finding first follow following found full further general great happen happened happens hard having held help hold however instead issue item items just kind large last late later least less likely little live longer lot main making matter mean means need needed needs new next normal normally often old open order part people person plan planned plans point possible possibility previous probable problem proof proper properly prove quite rather read ready really reason recently remain remains replaces return right running same set several short simply small soon sort start started starts stay stays step stop stopped stops supposed suspected taking tells time times top total towards tried try trying turn turned usual usually visit wait waiting way whole word words write written wrong wrote
";

/// Korean words as they are, those of one syllable also with a particle.
const KOREAN: &str = "
    ㅋㅋ ㅎㅎ ㅠㅠ 가 개 거 건 걸 것 게 곳 과 권 그 꼭 네 년 는 님 다 다들 달 더 도 됨 둘 듯 등 때 또 로 를 마리 만 명 못 뭐 및 번 분 수 시 시간
    글쎄 넵 네네 딱 늘 결국 아무도 제대로 건지 건진 한해 한해서
    씨 아 아마 아무튼 안 알 암튼 약 얘기 어 에 오 와 왜 우선 원 월 은 을 음 응 의 이 이번 일 일단 잘 장 저 전 좀 주 중 즉 쪽 쯤 참 초 층 한 함 헐
    호 후 날 날짜 다음 말 일 자리 점 상태 말고 끝내 온통 외 제가 저는 우린 내가 나는 나만 알지 하지 못한다 앎 차례 처음 마지막 저마다 각자 자꾸 계속 이번달 이번주 다음주 다음달 담달 담주 당분간 나중 나중에 언제 언제까지 어디 어디서 누가 누구 무엇 몇시 많이 조금 아주 매우 정말 진짜 거의 바로 먼저 같이 함께 각각 미정 필요 예정
";

/// What light Korean words start with.
const KOREAN_STARTS: &str = "
    가장 같 거 거기 것 결론 결정 계속 그거 그건 그곳 그날 그냥 그대로 그래도 그래서 그러나 그런데 그럼 그리고 근데 나온 나옴 나왔 너무 대신 됐 되 된 된다
    두었 둔다 때문 또는 라고 말하 말한 말했 모두 모르 모른 모름 몰라 못냄 못하 못함 못했 문제 본래 사람 새로 생각 수도 아마 아직 않 알려 알수 앞으로 얘기 어느
    어떡 어떤 어쩌면 얼마나 없 여기 완전 우리가 우리는 원래 의결 이거 이건 이미 이번에 이야기 이유 이제 있 적는 적었 적은 적음 전부 정도 정하 정한 정해 정했
    제일 젤 지금 지난 쪽으로 쯤 탓 하고 하기 하는 하지만 한다 합니 해서 해야 했
    가져 갔 겠 그런 그렇 나가 나눠 나눴 나오 남겨 남아 남은 남음 넣 놓 느낌 다녀 달라 달라진 대략 대로 동안 두기 드리 든다 들어 마시 만들 많 맞 묻는 바꾸 바꿔 바뀌 바뀐 받 버리 보이 봐 봤 비슷 빠지 빠진 빠짐 상태 써 쓰 아니 안내 앞 얼마 여러 오는 오늘 온다 올리 올림 와서 왔 원하 의심 이러 이렇 있었 자꾸 자주 작년 잡 저렇 적혀 적힌 조금 좋 주기 준다 줄지 차례 찾 채 처음 추정 크다 틀리 하나 하자 했다 확실
    밝혀 분명 불분명 불확실 가려내 뭔지 듯하 듯함 듯해 싶다 싶은 텐데 헷갈 미상 건가 걸까 아닐까 탓인 쪽인 원인 까닭
";

/// What can follow a Korean noun.
const PARTICLES: &str = "은 는 이 가 을 를 의 에 엔 도 로 으로 만 와 과 랑 이랑 에서 에는 에도 까지 부터 이나 나 보다 들 쯤 씩 째 짜리 짜리로";

fn set(words: &'static str) -> HashSet<&'static str> {
    words.split_whitespace().collect()
}

static ENGLISH_SET: LazyLock<HashSet<&str>> = LazyLock::new(|| set(ENGLISH));
static KOREAN_SET: LazyLock<HashSet<&str>> = LazyLock::new(|| set(KOREAN));
/// By their first character.
static STARTS: LazyLock<HashMap<char, Vec<&str>>> = LazyLock::new(|| {
    let mut out: HashMap<char, Vec<&str>> = HashMap::new();
    for start in KOREAN_STARTS.split_whitespace() {
        out.entry(start.chars().next().unwrap_or_default())
            .or_default()
            .push(start);
    }
    out
});
static PARTICLE_SET: LazyLock<HashSet<&str>> = LazyLock::new(|| set(PARTICLES));

pub(super) fn is_light_english(word: &str) -> bool {
    ENGLISH_SET.contains(word)
}

pub(super) fn is_light_korean(word: &str) -> bool {
    KOREAN_SET.contains(word)
        || one_syllable(word)
            && word
                .chars()
                .next()
                .is_some_and(|c| KOREAN_SET.contains(c.to_string().as_str()))
        || word
            .chars()
            .next()
            .and_then(|c| STARTS.get(&c))
            .is_some_and(|all| all.iter().any(|s| word.starts_with(s)))
        || word.chars().all(|c| matches!(c as u32, 0x3130..=0x318F))
}

pub(super) fn is_particle(word: &str) -> bool {
    PARTICLE_SET.contains(word)
}

/// A Korean word of one syllable, or that with a particle: `흙`, `흙이`, `흙에서`.
pub(super) fn one_syllable(word: &str) -> bool {
    let mut chars = word.chars();
    let first = chars.next();
    first.is_some() && (chars.as_str().is_empty() || PARTICLE_SET.contains(chars.as_str()))
}
