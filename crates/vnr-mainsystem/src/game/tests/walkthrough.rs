//! Every heroine's ending, played on the choices of a published
//! walkthrough (妹でいこう！ 攻略, eonet.ne.jp/~you-m, Ver1.12 of
//! 2003-01-08), picked by their text in the order the walkthrough gives
//! them. The routes are played in its order on one game, as a player
//! would: ユマ's opens only once 麻由夏, 秋帆, 春瑠 and 冬乃 have
//! ended (system bits 100 to 103).

use super::*;

/// The opening's first choices, the same on most routes.
const OPENING: [&str; 3] = [
    "今の娘、見覚えがあるような…？",
    "そこにドアがあるから",
    "さっきの銃に秘密が！？",
];

/// The first days of リコ's, ユマ's and エナ's routes.
const SIDE: [&str; 24] = [
    "今の娘、見覚えがあるような…？",
    "そこにドアがあるから",
    "さっきの銃に秘密が！？",
    "悪い",
    "見ない",
    "お前の正体を話せ",
    "してない",
    "知りたい",
    "してみたいから",
    "恋人",
    "秘密☆",
    "好き",
    "無理矢理開ける",
    "起こす",
    "とにかく説得してみる",
    "うれしい",
    "妹たちに勉強を教えてやる",
    "妹たちに勉強を教える",
    "時間を稼ぐ",
    "補習に耐え忍ぶ我慢強い心が……",
    "俺は、ああいうのが、大好きなんだ",
    "妹たちと遊びに行く",
    "麻婆豆腐が好きだもんな",
    "倉橋のことか",
];

/// The routes, by the `Ending` heroine they reach.
fn routes() -> Vec<(usize, Vec<&'static str>)> {
    let akiho_haruru = [
        "悪い",
        "見ない",
        "お前の正体を話せ",
        "してない",
        "知りたい",
        "してみたいから",
        "恋人",
    ];
    let to_the_exams = ["麻由夏が出てくるのを待つ", "慈愛に満ちた視線で見守る"];
    vec![
        (
            0,
            [
                "今の娘、見覚えがあるような…？",
                "女の子が入っているとは思わなかった",
                "さっきの銃に秘密が！？",
                "いい",
                "見ない",
                "お前の正体を話せ",
                "してない",
                "知りたい",
                "してみたいから",
                "麻由夏",
                "好き",
                "無理矢理開ける",
                "昨日を思い出して脱がしてみる",
                "とにかく説得してみる",
                "うれしい",
                "妹たちに勉強を教えてやる",
                "妹たちに勉強を教える",
                "時間を稼ぐ",
                "洗脳銃が…",
                "誤解だ！　あれは、俺の本じゃない",
                "妹たちと遊びに行く",
                "麻婆豆腐が好きだもんな",
                "気になる",
                "邪魔する",
                "食べない",
            ]
            .to_vec(),
        ),
        (
            3,
            [
                "今の娘、見覚えがあるような…？",
                "女の子が入っているとは思わなかった",
                "さっきの銃に秘密が！？",
                "いい",
                "見ない",
                "目を瞑れ！",
                "してない",
                "知りたい",
                "してみたいから",
                "恋人",
                "秘密☆",
                "嫌い",
                "麻由夏が出てくるのを待つ",
                "小刀を奪い取る",
                "うれしい",
                "妹たちに勉強を教えてやる",
                "妹たちに勉強を教える",
                "洗脳銃を使う",
                "洗脳銃が…",
                "あくまで、興味があるというだけで…",
                "家でのんびりする",
                "よし。星を見よう",
                "いいよ",
                "冬乃の様子を見に行く",
                "押入の中を覗く",
                "恋人だと思って愛している",
                "行かないぞ",
                "分かったよ",
                "冬乃が好きだ",
                "校門の前に行く",
                "冬乃を残してはいけないよ",
                "それは俺じゃない",
                "違う。気にするな",
                "ああ、頼む。",
                "本当のことを話す",
                "俺が様子を見てくるよ",
            ]
            .to_vec(),
        ),
        (
            2,
            [
                &OPENING[..],
                &akiho_haruru,
                &["麻由夏", "嫌い"],
                &to_the_exams,
                &[
                    "うれしい",
                    "自分の勉強優先",
                    "期末試験の勉強をする",
                    "って、家族じゃなくて……",
                    "まだ見ぬ女の子が……",
                    "時間を稼ぐ",
                    "最終兵器妹「秋帆」が……",
                    "俺は、ああいうのが、大好きなんだ",
                    "家でのんびりする",
                    "青汁が好きだもんな",
                    "倉橋のことか",
                    "関係あると思う",
                    "様子を見に行く",
                    "その必要はない",
                    "秋帆をなだめすかす",
                    "挿入する",
                    "秋帆を抱きしめる",
                ],
            ]
            .concat(),
        ),
        (
            1,
            [
                &OPENING[..],
                &akiho_haruru,
                &["美織", "好き"],
                &to_the_exams,
                &[
                    "うれしい",
                    "自分の勉強優先",
                    "期末試験の勉強をする",
                    "って、家族じゃなくて……",
                    "倉橋美織が……",
                    "洗脳銃を使う",
                    "終わるまで待ってる",
                    "また来るからな！　覚えとけ",
                    "なに言ってんだよ……",
                    "ダメでも行く",
                    "俺は、ああいうのが、大好きなんだ",
                    "春瑠の見舞いに行く",
                    "もう少し寝る",
                    "美織が悪いと思う",
                    "見なかったふりをする",
                    "春瑠のところへ行く",
                    "行く",
                    "それでも行く",
                    "裏口から忍び込むんだったな",
                    "耳をそば立てて、中の様子をうかがう",
                    "プレゼントを置いて帰る",
                    "「寝てたから、帰るよ」と書く",
                    "見た",
                    "ホントは見てないんだ",
                    "俺の彼女だ",
                    "春瑠",
                    "話さない",
                    "春瑠",
                    "愛",
                    "恋煩いだったりして",
                    "俺",
                    "今日はしない",
                    "俺が春瑠を送っていくよ",
                ],
            ]
            .concat(),
        ),
        (
            5,
            [
                &OPENING[..],
                &[
                    "悪い",
                    "見ない",
                    "お前の正体を話せ",
                    "した",
                    "知りたい",
                    "してみたいから",
                    "恋人",
                    "美織",
                    "好き",
                ],
                &to_the_exams,
                &[
                    "うれしくない",
                    "自分の勉強優先",
                    "期末試験の勉強をする",
                    "って、家族じゃなくて……",
                    "倉橋美織が……",
                    "洗脳銃を使う",
                    "終わるまで待ってる",
                    "また来るからな！　覚えとけ",
                    "実は俺も……",
                    "ダメでも行く",
                    "誤解…なのかな？",
                    "あくまで、興味があるというだけで……",
                    "春瑠の見舞いに行く",
                    "仕方なく起きる",
                    "じゃあ、夕方に",
                    "春瑠の見舞いに行く",
                    "美織が正しいと思う",
                    "もう一度キスをする",
                    "郁子に教える",
                    "郁子を追いかける",
                    "春瑠のところへ行く",
                    "行かない",
                    "美織のことは、そう言う目で見てないよ",
                    "美織のことか",
                    "実はある",
                    "素直にしてもらう",
                    "したい",
                    "妹たちを手伝う",
                    "好きだよ…",
                    "そばにいてあげたい人がいるんだ",
                ],
            ]
            .concat(),
        ),
        // 郁子's route is 愚者の館's (sagaoz.net/foolmaker), but for one
        // choice. Both walkthroughs answer おやすみ on 7/30, which in these
        // scripts sets her count (system[104]) to 美織's (system[103])
        // plus one, a slip that Overflow's update may have mended; 731mi
        // then skips the choice that leads to her unless the count is 5
        // or more. 好きだよ… leaves it as it is.
        (
            6,
            [
                "今の娘、見覚えがあるような…？",
                "女の子が入ってるとは思わなかった",
                "さっきの銃に秘密が！？",
                "いい",
                "見ない",
                "お前の正体を話せ",
                "した",
                "知りたい",
                "してみたいから",
                "麻由夏",
                "好き",
                "麻由夏が出てくるのを待つ",
                "とにかく説得してみる",
                "うれしくない",
                "自分の勉強優先",
                "期末試験の勉強をする",
                "って、家族じゃなくて……",
                "郁子が……",
                "時間を稼ぐ",
                "終わるまで待ってる",
                "わかった。もう来ないよ",
                "なに言ってんだよ……",
                "明日謝る",
                "誤解だ！あれは、俺の本じゃない",
                "妹たちと遊びに行く",
                "ドリアンが好きだもんな",
                "もう少し寝る",
                "美織が悪いと思う",
                "郁子に教える",
                "郁子を追いかける",
                "行かずに寝る",
                "言えてる",
                "郁子のことか",
                "経験はない",
                "まだ考えてない",
                "町に出る",
                "好きだよ…",
                "謙吾になりすます",
                "そばにいてあげたい人がいるんだ",
                "郁子の気持ちを忘れようと洗脳銃を使った",
            ]
            .to_vec(),
        ),
        (
            4,
            [
                "今の娘、見覚えがあるような…？",
                "女の子が入っているとは思わなかった",
                "さっきの銃に秘密が！？",
                "悪い",
                "見ない",
                "お前の正体を話せ",
                "した",
                "知りたい",
                "してみたいから",
                "麻由夏の母",
                "麻由夏が出てくるのを待つ",
                "慈愛に満ちた視線で見守る",
                "うれしい",
                "自分の勉強優先",
                "期末試験の勉強をする",
                "母さんが……",
                "チャンス！",
                "時間を稼ぐ",
                "補修に堪え忍ぶ我慢強い心が……",
                "誤解だ！　あれは、俺の本じゃない",
                "家でのんびりする",
                "寝室",
                "いや、寝ているんだろう",
                "母さんのことが気になって……",
                "とりあえず触ってみる",
                "ごめんなさい……と素直に謝る",
                "胸を…揉んだこと？",
                "好きだから",
                "草むしりのことか",
                "邪魔する",
                "食べる",
                "母への気持ちは本物だ",
            ]
            .to_vec(),
        ),
        (
            8,
            [
                "今の娘、見覚えがあるような…？",
                "そこにドアがあるから",
                "さっきの銃に秘密が！？",
                "悪い",
                "窓の外を見る",
                "お前の正体を話せ",
                "した",
                "知りたい",
                "してみたいから",
                "恋人",
                "秘密☆",
                "好き",
                "麻由夏が出てくるのを待つ",
                "慈愛に満ちた視線で見守る",
                "うれしくない",
                "自分の勉強優先",
                "気分転換に出かける",
                "声をかける",
                "時間を稼ぐ",
                "最終兵器妹「秋帆」が……",
                "家でのんびりする",
                "青汁が好きだもんな",
                "新任の教師だ",
                "倉橋のことか",
            ]
            .to_vec(),
        ),
        (7, [&SIDE[..], &["邪魔しない", "食べる"]].concat()),
        (
            10,
            [
                &SIDE[..],
                &[
                    "邪魔する",
                    "食べない",
                    "むしろユマのほうが好きだぞ",
                    "考えてみたら、ユマのこと好き…かも",
                    "ユマのことが愛おしくなった",
                ],
            ]
            .concat(),
        ),
        (
            9,
            [
                &SIDE[..],
                &[
                    "邪魔する",
                    "食べない",
                    "そうだよ。俺はエナのことが気になるよ",
                    "どっちかっていうと恋人",
                    "パペッティアの儀式をする",
                ],
            ]
            .concat(),
        ),
    ]
}

/// A choice's text without the marks the walkthrough writes differently.
fn plain(text: &str) -> String {
    text.chars()
        .filter(|c| !"☆　 …。、！？!?・「」".contains(*c))
        .collect()
}

/// The option the walkthrough means by `want`: the same text, or one
/// holding the other, or failing that the most characters in common
/// (the walkthrough has a typo or two).
fn find(items: &[Item], want: &str) -> Option<usize> {
    let want = plain(want);
    let texts: Vec<String> = items.iter().map(|i| plain(&i.text)).collect();
    if let Some(i) = texts.iter().position(|t| *t == want) {
        return Some(i);
    }
    if let Some(i) = texts
        .iter()
        .position(|t| t.contains(&want) || want.contains(t.as_str()))
    {
        return Some(i);
    }
    let common = |t: &str| t.chars().filter(|c| want.contains(*c)).count();
    let (i, n) = texts
        .iter()
        .enumerate()
        .map(|(i, t)| (i, common(t)))
        .max_by_key(|&(_, n)| n)?;
    (n * 4 >= want.chars().count() * 3).then_some(i)
}

/// Plays `route` from a new game, skipping, through the staff roll to the
/// game's end; gives the heroine whose roll it was, and the choices the
/// walkthrough does not name (their first option is taken). What the
/// game keeps across playthroughs stays in `game`.
fn follow(game: &mut Game, route: &[&str]) -> (Option<usize>, Vec<String>) {
    game.engine.player.skip_unread = true;
    game.start(Start::NewGame).unwrap();
    let mut at = 0;
    let mut reached = None;
    let mut unnamed = Vec::new();
    for frame in 0..50_000_000u64 {
        game.engine.frame = frame;
        game.engine.skipping = true;
        match &game.engine.mode {
            Mode::Choice { items, .. } => {
                let found = route.get(at).and_then(|want| find(items, want));
                let i = match found {
                    Some(i) => {
                        at += 1;
                        i
                    }
                    None => {
                        let texts: Vec<&str> = items.iter().map(|i| i.text.as_str()).collect();
                        unnamed.push(format!(
                            "{} @{}: {} (next: {:?})",
                            game.vm.script_name(),
                            game.vm.ip(),
                            texts.join(" / "),
                            route.get(at)
                        ));
                        0
                    }
                };
                game.pick(i);
            }
            Mode::Ending { steps, .. } if reached.is_none() => {
                let picture = steps[0].picture.as_deref().unwrap_or("");
                reached = HEROINES
                    .iter()
                    .position(|h| picture.starts_with(&format!("SYSDAT/{h}ED")));
                assert_eq!(
                    at,
                    route.len(),
                    "{reached:?}, choices left: {:?}",
                    &route[at..]
                );
            }
            Mode::Paused if reached.is_some() => {
                assert_eq!(game.engine.event.take(), Some(SessionEvent::ToMenu));
                return (reached, unnamed);
            }
            Mode::Paused => {
                panic!(
                    "the game ended in {} without its staff roll, {at} of {} choices, {unnamed:?}",
                    game.vm.script_name(),
                    route.len()
                );
            }
            _ => {}
        }
        game.engine.clicked = true;
        game.tick();
        game.run();
    }
    panic!("no end, in {}", game.vm.script_name());
}

#[test]
fn every_heroine_has_her_ending() {
    let Some(dir) = game_dir() else { return };
    let mut failed = Vec::new();
    // In the walkthrough's order: some routes open only after others.
    let mut game = Game::new(&dir, String::new()).unwrap();
    for (heroine, route) in routes() {
        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| follow(&mut game, &route)));
        match result {
            Ok((reached, unnamed)) => {
                eprintln!("{}: {reached:?}, unnamed {unnamed:#?}", HEROINES[heroine]);
                if reached != Some(heroine) {
                    failed.push(format!("{} reached {reached:?}", HEROINES[heroine]));
                }
            }
            Err(_) => failed.push(format!("{} failed", HEROINES[heroine])),
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
