//! Единицы измерения: целые EMU (ADR-0001 п. 3). Все решения о переносе принимаются на целых
//! числах, без `f32`/`f64`.

/// EMU (English Metric Unit) — единица OOXML. В API — `i32`, внутри вычислений — `i64`.
pub type Emu = i32;

/// 1 пункт = 12 700 EMU.
pub const EMU_PER_PT: i64 = 12_700;
/// 1 полупункт (единица `w:sz` в OOXML) = 6 350 EMU.
pub const EMU_PER_HALF_PT: i64 = 6_350;
/// 1 мм = 36 000 EMU.
pub const EMU_PER_MM: i64 = 36_000;
/// 1 CSS px при 96 dpi = 9 525 EMU.
pub const EMU_PER_CSS_PX: i64 = 9_525;
/// Межстрочный интервал «одинарный» в единицах `w:line` (240 = 1,0).
pub const LINE_240: i64 = 240;

/// Миллиметры в EMU.
pub const fn mm(v: i32) -> Emu {
    // 2^31 / 36 000 ≈ 59 652 мм — больше любого листа.
    v * EMU_PER_MM as i32
}

/// Десятые доли миллиметра в EMU (`mm_tenths(125)` = 12,5 мм).
pub const fn mm_tenths(v: i32) -> Emu {
    v * (EMU_PER_MM as i32 / 10)
}

/// Размер шрифта в EMU по значению в полупунктах.
pub const fn half_pt_to_emu(half_pt: u16) -> i64 {
    half_pt as i64 * EMU_PER_HALF_PT
}

/// Перевод суммы ширин в единицах шрифта в EMU: одно деление на отрезок, округление вниз
/// (ADR-0001 п. 3). `units` — сумма advance width, `size_emu` — кегль в EMU.
pub const fn units_to_emu(units: i64, size_emu: i64, units_per_em: u16) -> i64 {
    let upm = if units_per_em == 0 {
        1
    } else {
        units_per_em as i64
    };
    (units * size_emu).div_euclid(upm)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gost_page_in_emu() {
        // ТЗ 9: A4 210 × 297 мм; поля 30/10/20/20 мм.
        assert_eq!(mm(210), 7_560_000);
        assert_eq!(mm(297), 10_692_000);
        assert_eq!(mm_tenths(125), 450_000); // абзацный отступ 1,25 см
        assert_eq!(half_pt_to_emu(28), 177_800); // 14 пт
    }

    #[test]
    fn units_to_emu_floors_once() {
        // 1000 единиц из 2048 при 14 пт: 1000 · 177 800 / 2048 = 86 816,40… → 86 816
        assert_eq!(units_to_emu(1000, 177_800, 2048), 86_816);
        assert_eq!(units_to_emu(-1000, 177_800, 2048), -86_817);
        assert_eq!(units_to_emu(5, 10, 0), 50);
    }
}
