//! Everyday words that a note and a document have for the same thing: `ripped` and `torn`, 버리다 and 폐기.
//! Only words that may stand for each other wherever they are said; what is opposite, or more or less, is in no
//! group.

use std::collections::HashMap;
use std::sync::LazyLock;

/// What the words of a group start with, one group on a line.
const KOREAN: &str = "
    작년 지난해
    지난번 저번 먼젓번 이전 요전
    어제 전날
    매일 날마다 하루 일일
    매주 주마다 주간
    새벽 아침 오전
    점심 정오 한낮
    저녁 밤에 밤엔
    바꾸 바꿔 바꿨 바뀌 바뀐 교체 변경 갈아 갈았 갈고 교환
    버리 버려 버렸 버림 버립 폐기 내버
    사기 사서 샀다 샀음 산다 구매 구입 사들
    빌리 빌려 빌린 빌림 대여 대출
    돌려 돌려주 반납 되돌 반환
    고치 고쳐 고쳤 고침 수리 손보 손봐 손봤 수선
    고장 망가 먹통
    맡기 맡겨 맡겼 맡김 의뢰
    주문 시키 시켜 시켰 시킴 발주
    옮기 옮겨 옮겼 옮김 이동 이전
    꺼내 꺼냈 빼냈 빼내
    치우 치워 치웠 치움 뺐다 뺐음 뺐고 빼둠 뺀다 빼기 제외
    끄기 끕시 껐다 껐음 끈다 끄는 꺼요 꺼라 소등
    켜기 켭시 켰다 켰음 켠다 켜는 켜요 켜둔 점등
    닫기 닫는 닫음 닫다 닫았 닫고 닫힘 폐점 마감
    잠그 잠가 잠갔 잠금
    연다 열기 열고 열어 열었 개장 개점
    전화 통화 연락
    손님 고객 방문객
    아이 꼬마 애들 어린이 어린
    엄마 어머니 모친
    아빠 아버지 부친
    할머니 조모
    사장 주인 대표
    직원 종업원 일꾼
    비번 비밀번호 암호 패스워드
    화장실 변소
    창고 광에
    가격 값은 값이 값을 요금 금액 비용
    대여료 임대료
    무료 공짜
    늦어 늦게 늦은 늦음 늦추 늦춰 지연 미뤄 미루 미룸 연기한 연기됨 연기했 밀렸 밀림 밀려
    당기 당겨 당겼 앞당
    줄이 줄여 줄였 줄임 줄인 감축 축소 단축
    늘리 늘려 늘렸 늘림 늘린 확대 증가 늘었 늘어났
    빠르 빨리 서둘 급하 급히 서두
    모자라 모자란 부족 달랑 동나 동났 떨어져가
    망설 주저
    찢어 찢김 찢겼 해졌 해진 해짐 터졌 터진 터짐
    깨졌 깨진 깨짐 금이 금간 파손
    젖은 젖어 젖었 젖음 물기 축축 눅눅 습한 습기 질척 질퍽
    마른 말라 말려 말렸 말림 말린 건조
    새는 새서 새고 샌다 샜다 누수 샌걸
    더러 지저분 때가 오염
    닦기 닦아 닦았 닦고 닦음 청소 씻어 씻고 씻기 세척
    뜨겁 뜨거 고온
    춥다 추워 추운 추움 차갑 차가 썰렁
    무겁 무거 묵직
    색깔 색이 빛깔 색상 색은 색을
    바랬 바래 바램 변색 누렇 누래
    흐릿 흐리 흐려 탁하 탁한 탁해 뿌옇
    냄새 악취 향이
    시끄 소음 소리
    미끄 미끌
    헐거 헐렁 늘어난 늘어졌 느슨
    꽉차 가득 만석 만원사례
    비었 비어 비우 빈자리 공석
    아프 아파 아팠 편찮 통증
    다쳤 다친 다침 부상
    죽었 죽은 죽음 폐사
    먹이 사료 모이
    먹기 먹는 먹고 먹음 섭취 복용
    밥은 밥을 식사 끼니
    묵는 묵기 숙박 머무 머물
    쉬는 쉰다 쉬기 쉼은 쉽니 휴무 휴업 휴관 휴일
    모이 모인 모임 모여 집합 회합
    참가 참석 참여 출석
    안내문 안내지 전단
    알리 알림 알린 공지 고지 통보
    적어 적는 적기 적음 기록 기재 써둔 써둠 써놓
    읽기 읽는 읽어 읽고 낭독
    묻기 묻는 물어 물었 물음 문의 질문
    부탁 요청 요구
    승낙 허락 허가 승인
    거절 거부
    확인 점검 살펴 살핀 검사
    신청 접수
    제출 내기 내고 내는
    마치 마친 마쳐 마쳤 끝나 끝난 끝났 끝냄 끝낸 종료 완료
    시작 개시 착수
    고르 골라 고른 고름 선택 선정
    나누 나눠 나눈 나눔 배분 분배
    붙이 붙여 붙였 붙임 부착
    떼기 떼어 떼고 떼냈 떼낸 제거 없애 없앤 없앰
    걸어 걸기 걸린 걸려 걸었 매달
    쌓기 쌓아 쌓인 쌓임 적재
    담기 담아 담는 담음 담긴
    보관 간수 넣어 넣기 넣고 넣음 넣었
    자르 잘라 자른 자름 잘랐 절단 썰어 썰기
    섞기 섞어 섞는 섞음 혼합
    데우 데워 데운 데움 가열
    식혀 식히 식힌 식힘 냉각
    나르 날라 나른 운반 실어 싣기 싣고 싣는 운송 배송 배달
    운전 몰고 몰아
    걷기 걸어서 도보
    근처 부근 가까
    바깥 밖에 밖으 외부 야외
    안쪽 내부 속에
    위쪽 윗쪽 윗칸 위칸 상단
    아래 아랫 밑에 밑에서 하단
    뒤쪽 뒷쪽 뒷면 뒤에
    앞쪽 전면 앞면
    가운 중앙 중간 한복판
    구석 모퉁 귀퉁
    차례 순서 순번 순으
    똑같 동일 변화
    연달 연속 연이 잇달 내리
    가끔 이따금 간혹 때때 종종
    절반 반으 반쯤
    혼자 홀로 단독
    싫다 싫어 꺼려 꺼리
    위험 아슬
    조심 주의
    장마 큰비 폭우 호우
    햇빛 햇볕 볕에 볕이 해가 직사광
    겉피 껍질 겉껍 외피
    속심 심이 안쪽심
    노끈 끈으 줄로
    의자 걸상
    책상 탁자 테이블
    천장 천정
    마당 뜰에 뜰은
    승용차 자동차 차량 차를
    사진 촬영
    그림 삽화
    노래 곡은 곡을
    악보 보면
    인쇄 뽑은 출력 프린트 찍은
    편지 서신 손편지
    상자 박스
    봉투 봉지
    수건 타월
    이불 이부자리 침구 홑이불 솜이불
    옷은 옷을 의류
    신발 구두 운동화
    약을 약은 의약
    동물 짐승
    고기 육류
    채소 야채 푸성
    돈은 돈을 현금 자금
    보증금 예치금
    월급 급여 봉급 임금
    영수증 전표
    담당 맡은 맡는 맡아 맡고 맡았 책임
    교대 당번 근무
    연습 훈련
    시험 테스트
    공사 시공 보수
    정전 전기가
    전선 전깃줄 배선 전원선
    전등 조명 불빛 등은
    기계 장비 기기 설비
    부품 자재
    기름 연료 오일
    묵은 오래된 오래 낡은
    새것 신품 새로
";

const ENGLISH: &str = "
    begin begins began beginning start starts started
    fix fixed fixes repair repaired repairs mend mended patched
    broken broke bust busted faulty dead
    rip ripped torn tear tears
    shut shuts close closes closed closing
    buy buys bought purchase purchased
    book booked booking reserve reserved reservation
    kid kids child children
    mum mom mother
    dad father
    fell fallen toppled collapsed
    leak leaks leaking leaked drips dripping
    stick sticks sticking stuck jam jams jammed
    lift raise raised lifted
    shove push pushed shoved
    damp wet soaked soggy
    phone phoned ring rang call called telephone
    cheap inexpensive
    swap swapped replace replaced exchange exchanged
    bin binned discard discarded chuck chucked
    loan lent lend borrow borrowed
    pick collect collected collection pickup
    drop deliver delivered delivery
    late overdue delayed
    cost costs price fee charge
    fine fines penalty
    spare extra additional
    guess estimate roughly approximately
    vague unclear uncertain
    remember recall
    dusk sunset
    dawn sunrise
    midday noon
    rota roster schedule timetable
    boss manager
    doc doctor
    vet veterinary
    veg vegetables vegetarian veggie
    tap faucet
    rubbish trash garbage
    lorry truck
    biscuit biscuits cookie cookies
    sofa couch
    pavement sidewalk
    holiday vacation
    smell smells smelled odour stink stinks
    noisy loud
    empty emptied
    brim full
    old older elderly
    needs requires required
    allowed permitted
    banned forbidden prohibited
    scared afraid
    ill sick unwell
    hurt injured
    tidy clean cleaned
    dirty filthy grubby
    heavy weighty
";

type Groups = HashMap<&'static str, Vec<usize>>;

fn groups(all: &'static str) -> Groups {
    let mut out = Groups::new();
    for (n, line) in all.lines().enumerate() {
        for word in line.split_whitespace() {
            out.entry(word).or_default().push(n);
        }
    }
    out
}

static KOREAN_GROUPS: LazyLock<Groups> = LazyLock::new(|| groups(KOREAN));
static ENGLISH_GROUPS: LazyLock<Groups> = LazyLock::new(|| groups(ENGLISH));

/// The groups that a Korean word is in, with whatever ending.
pub(super) fn of_korean(word: &str) -> Vec<usize> {
    let ends = word.char_indices().map(|(i, c)| i + c.len_utf8()).skip(1);
    ends.take(4)
        .filter_map(|end| KOREAN_GROUPS.get(&word[..end]))
        .flatten()
        .copied()
        .collect()
}

/// The groups that an English word is in, folded.
pub(super) fn of_english(word: &str) -> &'static [usize] {
    ENGLISH_GROUPS.get(word).map_or(&[], Vec::as_slice)
}
