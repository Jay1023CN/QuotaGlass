//! A small surprise the first time the panel opens on a day worth marking. The list matches the Mac version.

use crate::when::{civil, Local};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Festival {
    pub name: &'static str,
    pub greeting: &'static str,
    /// A character from Segoe UI Symbol.
    pub symbol: &'static str,
}

/// Month and day of 春节, 元宵, 端午, 七夕, 中秋 and 重阳, from 2026 on.
const LUNAR: [[u16; 6]; 20] = [
    [217, 303, 619, 819, 925, 1018],
    [206, 220, 609, 808, 915, 1008],
    [126, 209, 528, 826, 1003, 1026],
    [213, 227, 616, 816, 922, 1016],
    [203, 217, 605, 805, 912, 1005],
    [123, 206, 624, 824, 1001, 1024],
    [211, 225, 612, 812, 919, 1012],
    [131, 214, 601, 801, 908, 1001],
    [219, 305, 620, 820, 927, 1020],
    [208, 222, 610, 810, 916, 1009],
    [128, 211, 530, 828, 1004, 1027],
    [215, 301, 618, 817, 924, 1017],
    [204, 218, 607, 807, 913, 1007],
    [124, 207, 527, 826, 1002, 1026],
    [212, 226, 614, 814, 920, 1014],
    [201, 215, 603, 803, 910, 1003],
    [122, 205, 622, 822, 928, 1022],
    [210, 224, 611, 811, 917, 1011],
    [130, 213, 531, 731, 1005, 1029],
    [217, 303, 619, 819, 925, 1018],
];

const fn festival(name: &'static str, greeting: &'static str, symbol: &'static str) -> Option<Festival> {
    Some(Festival { name, greeting, symbol })
}

fn date(day: i64) -> (i64, u16) {
    let (year, month, day) = civil(day);
    (year, (month * 100 + day) as u16)
}

fn lunar(day: i64) -> Option<usize> {
    let (year, date) = date(day);
    LUNAR.get(usize::try_from(year - 2026).ok()?)?.iter().position(|d| *d == date)
}

pub fn on(now: Local, all_full: bool) -> Option<Festival> {
    if lunar(now.day + 1) == Some(0) {
        return festival("除夕快乐", "辛苦一年，额度明年再用", "🎆");
    }
    match lunar(now.day) {
        Some(0) => return festival("新年好", "祝你今年额度常满", "🎆"),
        Some(1) => return festival("元宵快乐", "圆环也是圆的", "●"),
        Some(2) => return festival("端午安康", "吃个粽子再写", "🍃"),
        Some(3) => return festival("七夕快乐", "今天可以少写一点代码", "❤"),
        Some(4) => return festival("中秋快乐", "月亮满格，额度也是", "🌕"),
        Some(_) => return festival("重阳快乐", "登高望远，歇歇眼睛", "🍁"),
        None => {}
    }
    match date(now.day).1 {
        101 => festival("元旦快乐", "新的一年，从满格开始", "✨"),
        214 => festival("情人节快乐", "代码可以等，人不能等", "❤"),
        314 => festival("π 日快乐", "今天的圆环多转了 0.14 圈", "○"),
        401 => festival("愚人节快乐", "圆环倒着转，数字是真的", "🎭"),
        501 => festival("劳动节快乐", "让 AI 劳动，你休息", "☀"),
        601 => festival("儿童节快乐", "今天的 bug 可以明天修", "🎈"),
        1001 => festival("国庆快乐", "放假也有额度", "★"),
        1024 => festival("程序员节快乐", "1024，一切正常", "⌨"),
        1031 => festival("万圣节快乐", "不给额度就捣蛋", "🎃"),
        1224 => festival("平安夜快乐", "今晚早点休息", "❄"),
        1225 => festival("圣诞快乐", "愿你收到一张重置券", "❄"),
        1231 => festival("今年最后一天", "一起倒数", "✨"),
        _ if all_full => festival("三家都满格", "难得一见，放手去用", "✨"),
        _ if (2..5).contains(&now.hour) => festival("夜深了", "额度会恢复，你也需要", "🌙"),
        _ => None,
    }
}

pub fn is_april_fools(now: Local) -> bool {
    date(now.day).1 == 401
}

/// The last hour of the year, when the dials count down with you.
pub fn is_last_hour(now: Local) -> bool {
    date(now.day).1 == 1231 && now.hour == 23
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::when::days_from_civil;

    fn name(year: i64, month: u32, day: u32, hour: u32) -> &'static str {
        let now = Local { day: days_from_civil(year, month, day), hour, minute: 0, second: 0 };
        on(now, false).map_or("", |f| f.name)
    }

    #[test]
    fn lunar_and_fixed_days() {
        assert_eq!(name(2027, 2, 5, 12), "除夕快乐");
        assert_eq!(name(2027, 2, 6, 12), "新年好");
        assert_eq!(name(2030, 2, 3, 12), "新年好");
        assert_eq!(name(2026, 9, 25, 12), "中秋快乐");
        assert_eq!(name(2026, 12, 24, 3), "平安夜快乐");
        assert_eq!(name(2026, 11, 3, 3), "夜深了");
        assert_eq!(name(2026, 11, 3, 12), "");
        assert_eq!(name(2090, 1, 1, 12), "元旦快乐");
    }
}
