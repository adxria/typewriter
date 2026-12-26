//! Repairs typical recognition mistakes and turns lines into plain text.

use serde::{Deserialize, Serialize};

use super::Line;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    /// Drops furigana, and restores Japanese kanji and punctuation.
    #[default]
    #[serde(rename = "ja")]
    Japanese,
    /// Keeps the text exactly as it was recognized.
    #[serde(rename = "other")]
    Other,
}

pub fn to_text(mut lines: Vec<Line>, language: Language) -> String {
    if language == Language::Japanese {
        lines = without_furigana(lines);
        for line in &mut lines {
            line.text = restore_japanese(&line.text);
        }
    }
    lines
        .iter()
        .map(|line| line.text.trim())
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn without_furigana(lines: Vec<Line>) -> Vec<Line> {
    let keep: Vec<bool> = lines
        .iter()
        .map(|line| !lines.iter().any(|base| is_furigana_of(line, base)))
        .collect();
    lines
        .into_iter()
        .zip(keep)
        .filter_map(|(line, keep)| keep.then_some(line))
        .collect()
}

/// Furigana is small kana that sits right above a line with kanji, or right
/// beside it in vertical text.
fn is_furigana_of(line: &Line, base: &Line) -> bool {
    if !line.text.chars().all(|c| is_kana(c) || c.is_whitespace())
        || !base.text.chars().any(is_kanji)
    {
        return false;
    }

    let (small, large) = (line.bounds, base.bounds);
    // `gap` is the empty space between the two, `along` the position of the
    // middle of the small line along the large one.
    let (small_size, large_size, gap, along, length) = if base.vertical {
        (
            small.width,
            large.width,
            small.x - (large.x + large.width),
            small.y + small.height / 2 - large.y,
            large.height,
        )
    } else {
        (
            small.height,
            large.height,
            large.y - (small.y + small.height),
            small.x + small.width / 2 - large.x,
            large.width,
        )
    };
    small_size * 3 <= large_size * 2
        && (-small_size..=large_size / 2).contains(&gap)
        && (0..=length).contains(&along)
}

fn restore_japanese(text: &str) -> String {
    let japanese = text.chars().any(|c| is_kana(c) || is_kanji(c));
    text.chars()
        .map(|c| match c {
            '!' if japanese => '！',
            '?' if japanese => '？',
            _ => japanese_form(c),
        })
        .collect()
}

fn is_kana(c: char) -> bool {
    matches!(c, '\u{3041}'..='\u{309f}' | '\u{30a1}'..='\u{30ff}')
}

fn is_kanji(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '々')
}

/// Characters that only exist in simplified Chinese, each followed by its
/// Japanese form. Characters used in both languages must not be listed.
const CHINESE_TO_JAPANESE: &str = "\
    弹弾发発变変电電门門开開关関车車东東见見长長马馬鱼魚鸟鳥说説话話语語读読书書时時间間问問\
    闻聞过過还還进進运運远遠动動务務实実对対归帰战戦传伝单単严厳气気汉漢铁鉄银銀错錯镜鏡险険\
    验験团団图図围囲压圧坏壊处処备備头頭夺奪妇婦孙孫层層岛島师師带帯库庫应応废廃张張录録恶悪\
    怀懐态態总総惊驚戏戯护護报報择択挥揮损損换換敌敵无無显顕术術杀殺杂雑权権构構检検欢歓汤湯\
    决決测測济済满満灭滅灵霊热熱爱愛狱獄猎猟现現环環疗療监監确確离離种種积積稳穏穷窮竞競笔筆\
    紧緊红紅约約级級纪紀纯純线線组組细細终終经経结結绝絶统統续続维維绿緑编編缘縁网網罚罰职職\
    胜勝脑脳药薬荣栄获獲营営补補规規视視觉覚计計认認讨討让譲训訓议議记記讲講许許论論设設访訪\
    证証评評识識诉訴词詞试試诚誠详詳误誤请請诸諸课課调調谁誰谈談谜謎谢謝负負财財责責败敗货貨\
    质質贩販购購贵貴费費资資赏賞转転轮輪软軟轻軽载載较較输輸边辺达達迟遅适適选選遗遺邮郵释釈\
    针針钢鋼铃鈴铅鉛铜銅锁鎖锅鍋锐鋭键鍵闭閉阅閲队隊阳陽阴陰阵陣阶階际際陆陸隐隠难難雾霧顶頂\
    项項顺順顾顧领領频頻题題颜顔额額风風飞飛饭飯饮飲饰飾馆館驱駆骑騎鲜鮮鸣鳴龄齢龙竜";

fn japanese_form(c: char) -> char {
    let mut characters = CHINESE_TO_JAPANESE.chars();
    while let (Some(chinese), Some(japanese)) = (characters.next(), characters.next()) {
        if chinese == c {
            return japanese;
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ocr::Bounds;

    fn line(text: &str, [x, y, width, height]: [i32; 4], vertical: bool) -> Line {
        Line {
            text: text.into(),
            bounds: Bounds {
                x,
                y,
                width,
                height,
            },
            vertical,
        }
    }

    #[test]
    fn drops_furigana_above_horizontal_text() {
        let lines = vec![
            line("ふる", [48, 30, 26, 14], false),
            line("かぎ", [116, 30, 26, 14], false),
            line("古い鍵を拾った。", [48, 50, 230, 36], false),
        ];
        assert_eq!(to_text(lines, Language::Japanese), "古い鍵を拾った。");
    }

    #[test]
    fn drops_furigana_beside_vertical_text() {
        let lines = vec![
            line("あめ", [132, 20, 14, 28], true),
            line("雨が降る", [100, 20, 30, 130], true),
        ];
        assert_eq!(to_text(lines, Language::Japanese), "雨が降る");
    }

    #[test]
    fn keeps_kana_that_is_not_furigana() {
        let same_size = vec![
            line("はい", [48, 10, 60, 34], false),
            line("古い鍵", [48, 50, 110, 36], false),
        ];
        assert_eq!(to_text(same_size, Language::Japanese), "はい\n古い鍵");

        let far_away = vec![
            line("ふる", [48, 0, 26, 14], false),
            line("古い鍵", [48, 90, 110, 36], false),
        ];
        assert_eq!(to_text(far_away, Language::Japanese), "ふる\n古い鍵");
    }

    #[test]
    fn restores_japanese_characters() {
        assert_eq!(restore_japanese("手榴弹"), "手榴弾");
        assert_eq!(restore_japanese("なに!?"), "なに！？");
        assert_eq!(restore_japanese("What!?"), "What!?");
    }

    #[test]
    fn leaves_other_languages_alone() {
        let lines = vec![line("子弹!", [0, 0, 50, 20], false)];
        assert_eq!(to_text(lines, Language::Other), "子弹!");
    }

    #[test]
    fn character_table_is_consistent() {
        let characters: Vec<char> = CHINESE_TO_JAPANESE.chars().collect();
        assert_eq!(characters.len() % 2, 0);
        for pair in characters.chunks(2) {
            assert!(pair.iter().all(|&c| is_kanji(c)), "{pair:?}");
            assert_ne!(pair[0], pair[1]);
            assert_eq!(japanese_form(pair[1]), pair[1], "{pair:?}");
        }
    }
}
