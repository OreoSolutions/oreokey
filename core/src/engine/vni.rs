//! Luật gõ VNI: 1-5 → sắc huyền hỏi ngã nặng; 6 → mũ (â ê ô);
//! 7 → móc (ơ ư); 8 → trăng (ă); 9 → đ; 0 → xóa thanh.
//! Gõ lặp số để hủy — sau khi hủy, số đó thành ký tự thường tới hết từ.

use super::syllable::vowel_indices;
use super::{Letter, Tone, WordState};

pub fn apply_key(state: &mut WordState, c: char) {
    let lower = c.to_ascii_lowercase();
    if state.is_dead(lower) {
        state.letters.push(Letter::plain(c));
        return;
    }
    match lower {
        '1'..='5' => {
            let tone = match lower {
                '1' => Tone::Acute,
                '2' => Tone::Grave,
                '3' => Tone::Hook,
                '4' => Tone::Tilde,
                _ => Tone::Dot,
            };
            state.apply_tone_key(tone, c);
        }
        '0' => state.apply_tone_clear(c),
        '6' => {
            // Áp lên nguyên âm a/e/o chưa có dấu gần cuối nhất.
            if let Some(i) = rpos(state, |l| {
                matches!(l.base, 'a' | 'e' | 'o') && !l.has_mark()
            }) {
                state.letters[i].circ = true;
                return;
            }
            // Không còn chỗ áp → hủy mũ hiện có.
            if let Some(i) = rpos(state, |l| l.circ) {
                state.letters[i].circ = false;
                state.dead.push('6');
                state.letters.push(Letter::plain(c));
                return;
            }
            state.letters.push(Letter::plain(c));
        }
        '7' => {
            // Cặp uo liền kề bất kỳ trong cụm → ươ. Quét cả cụm (như Telex)
            // để ươi/ươu ("nguoi72", "ruou75") móc được cả cặp. Riêng vần mở
            // "uơ" (thuở, huơ) chỉ móc o.
            let vidx = vowel_indices(&state.letters);
            for w in vidx.windows(2) {
                let (i, j) = (w[0], w[1]);
                if j == i + 1
                    && state.letters[i].base == 'u'
                    && state.letters[j].base == 'o'
                    && !state.letters[i].has_mark()
                    && !state.letters[j].has_mark()
                {
                    state.letters[i].horn = !state.is_open_uo(i);
                    state.letters[j].horn = true;
                    return;
                }
            }
            // u ngay trước ơ ("thuơ", "quơ") không nhận móc riêng: cặp ươ chỉ
            // thành ở nhánh trên, nên 7 lặp ở đây là hủy như Telex "thuoww".
            let before_horned_o = |i: usize| {
                state.letters[i].base == 'u'
                    && state
                        .letters
                        .get(i + 1)
                        .is_some_and(|n| n.base == 'o' && n.horn)
            };
            if let Some(i) = (0..state.letters.len()).rev().find(|&i| {
                let l = &state.letters[i];
                matches!(l.base, 'u' | 'o') && !l.has_mark() && !before_horned_o(i)
            }) {
                state.letters[i].horn = true;
                return;
            }
            if state.letters.iter().any(|l| l.horn) {
                for l in state.letters.iter_mut() {
                    l.horn = false;
                }
                state.dead.push('7');
                state.letters.push(Letter::plain(c));
                return;
            }
            state.letters.push(Letter::plain(c));
        }
        '8' => {
            if let Some(i) = rpos(state, |l| l.base == 'a' && !l.has_mark()) {
                state.letters[i].breve = true;
                return;
            }
            if let Some(i) = rpos(state, |l| l.breve) {
                state.letters[i].breve = false;
                state.dead.push('8');
                state.letters.push(Letter::plain(c));
                return;
            }
            state.letters.push(Letter::plain(c));
        }
        '9' => {
            if let Some(i) = rpos(state, |l| l.base == 'd' && !l.stroke) {
                state.letters[i].stroke = true;
                return;
            }
            if let Some(i) = rpos(state, |l| l.stroke) {
                state.letters[i].stroke = false;
                state.dead.push('9');
                state.letters.push(Letter::plain(c));
                return;
            }
            state.letters.push(Letter::plain(c));
        }
        _ => state.push_letter(c),
    }
}

/// Quét MỌI chữ cái từ phải sang (không qua `vowel_indices` như Telex —
/// cố ý, không phải thiếu sót): lấy phải-nhất nghĩa là nguyên âm chính
/// luôn thắng u-trong-qu/i-trong-gi, còn các tổ hợp lệch (vd `qu7` khi
/// chưa có nguyên âm chính) sinh âm tiết bất khả và bị spell gate khôi
/// phục — hành vi cuối cùng vẫn đúng mà không cần lặp lại luật loại trừ.
fn rpos(state: &WordState, pred: impl Fn(&Letter) -> bool) -> Option<usize> {
    state.letters.iter().rposition(pred)
}

#[cfg(test)]
mod tests {
    use crate::engine::TypingMethod;

    fn v(keys: &str) -> String {
        crate::engine::testutil::raw_render(TypingMethod::Vni, keys, false, true)
    }

    #[test]
    fn tones() {
        assert_eq!(v("a1"), "á");
        assert_eq!(v("a2"), "à");
        assert_eq!(v("a3"), "ả");
        assert_eq!(v("a4"), "ã");
        assert_eq!(v("a5"), "ạ");
        assert_eq!(v("viet5"), "viẹt"); // không gõ 6 thì không có mũ
        assert_eq!(v("toan1"), "toán");
        assert_eq!(v("quy1"), "quý");
    }

    #[test]
    fn tone_cancel_and_remove() {
        assert_eq!(v("a11"), "a1");
        assert_eq!(v("a111"), "a11");
        assert_eq!(v("a12"), "à");
        assert_eq!(v("a10"), "a");
        assert_eq!(v("a0"), "a0");
    }

    #[test]
    fn marks() {
        assert_eq!(v("a6"), "â");
        assert_eq!(v("e6"), "ê");
        assert_eq!(v("o6"), "ô");
        assert_eq!(v("a66"), "a6");
        assert_eq!(v("u7"), "ư");
        assert_eq!(v("o7"), "ơ");
        assert_eq!(v("u77"), "u7");
        assert_eq!(v("a8"), "ă");
        assert_eq!(v("a88"), "a8");
        assert_eq!(v("d9"), "đ");
        assert_eq!(v("d99"), "d9");
        assert_eq!(v("vie65t"), "việt");
    }

    #[test]
    fn compound_words() {
        assert_eq!(v("du7o7ng2"), "dường");
        assert_eq!(v("duong72"), "dường");
        assert_eq!(v("d9uo7ng2"), "đường");
        assert_eq!(v("nguye64n"), "nguyễn");
    }

    #[test]
    fn uo_horn_with_final_vowel() {
        // ươi/ươu: số 7 gõ sau nguyên âm cuối vẫn móc cả cặp uo, như Telex.
        assert_eq!(v("tuoi7"), "tươi");
        assert_eq!(v("nguoi72"), "người");
        assert_eq!(v("ruou75"), "rượu");
        assert_eq!(v("nguoi77"), "nguoi7"); // gõ lặp vẫn hủy cả cặp
        assert_eq!(v("quo7"), "quơ"); // u sau q không thuộc cụm
        let strict = |keys: &str| {
            use crate::engine::testutil::type_str;
            use crate::engine::{Engine, EngineConfig, SpellMode};
            let mut e = Engine::new(EngineConfig {
                method: TypingMethod::Vni,
                spell_mode: SpellMode::Strict,
                modern_tone: false,
                macros_enabled: false,
                flexible_marks: true,
                censor_enabled: false,
                auto_capitalize: false,
                esc_revert: false,
            });
            type_str(&mut e, keys)
        };
        assert_eq!(strict("nguoi72"), "người");
        assert_eq!(strict("cuoi72"), "cười");
        assert_eq!(strict("ruou75"), "rượu");
    }

    #[test]
    fn open_uo_after_th_h_kh_hooks_only_o() {
        assert_eq!(v("thuo73"), "thuở");
        assert_eq!(v("thuo37"), "thuở");
        assert_eq!(v("huo7"), "huơ");
        assert_eq!(v("thuo7ng"), "thương");
        assert_eq!(v("huo7u"), "hươu");
        assert_eq!(v("d9uo7c5"), "được");
        assert_eq!(v("thuong7"), "thương");
    }

    #[test]
    fn repeated_7_cancels_open_uo_like_telex() {
        // "uơ" + 7 từng móc nốt chữ u ("thuo77" → "thươ") trong khi Telex
        // "thuoww" hủy về "thuow". Gõ lặp 7 phải hủy như mọi phím dấu khác.
        assert_eq!(v("thuo77"), "thuo7");
        assert_eq!(v("huo77"), "huo7");
        assert_eq!(v("khuo77"), "khuo7");
        assert_eq!(v("quo77"), "quo7"); // như Telex "quoww" → "quow"
                                        // Không hồi quy: móc tách, cặp ươ, nâng "uơ" khi có chữ theo sau.
        assert_eq!(v("u7o7"), "ươ");
        assert_eq!(v("thu7o7"), "thươ");
        assert_eq!(v("thuo7"), "thuơ");
        assert_eq!(v("thuo7ng"), "thương");
        assert_eq!(v("huo7u"), "hươu");
        assert_eq!(v("nguoi77"), "nguoi7");
        use crate::engine::testutil::type_str;
        use crate::engine::{Engine, EngineConfig, SpellMode};
        for mode in [SpellMode::Strict, SpellMode::Standard, SpellMode::Loose] {
            let mut e = Engine::new(EngineConfig {
                method: TypingMethod::Vni,
                spell_mode: mode,
                modern_tone: false,
                macros_enabled: false,
                flexible_marks: true,
                censor_enabled: false,
                auto_capitalize: false,
                esc_revert: false,
            });
            assert_eq!(type_str(&mut e, "thuo77"), "thuo7", "{mode:?}");
        }
    }

    #[test]
    fn plain_numbers_untouched() {
        assert_eq!(v("2026"), "2026");
        assert_eq!(v("x1"), "x1");
    }

    #[test]
    fn issue4_tone_before_mark_full_engine() {
        use crate::engine::testutil::type_str;
        use crate::engine::{Engine, EngineConfig, SpellMode, TypingMethod};
        let mk = || {
            Engine::new(EngineConfig {
                method: TypingMethod::Vni,
                spell_mode: SpellMode::Strict,
                modern_tone: false,
                macros_enabled: false,
                flexible_marks: true,
                censor_enabled: false,
                auto_capitalize: false,
                esc_revert: false,
            })
        };
        assert_eq!(type_str(&mut mk(), "thie16u"), "thiếu");
        assert_eq!(type_str(&mut mk(), "thieu61"), "thiếu"); // thứ tự cũ vẫn đúng
        assert_eq!(type_str(&mut mk(), "thie61t"), "thiết");
    }
}
