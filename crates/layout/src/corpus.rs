//! Синтетический обезличенный корпус для снимков и замеров раскладки (ADR-0001, «Критерии
//! выбора по прототипу P-1»): договор на 100+ страниц; кегль 12/13/14; интервал 1,0/1,15/1,5;
//! абзацный отступ 1,25 см; выравнивание по ширине, по левому краю, по центру и по правому
//! краю; жирный и курсив внутри абзаца; длинные слова и номера («3 500 000», «01-09/Д»);
//! кавычки «» и „“, тире, неразрывные пробелы, мягкие переносы.
//!
//! Генератор детерминирован: одинаковые параметры дают одинаковый документ на любой ОС.
//! Персональных данных нет: все названия и реквизиты вымышлены.

use crate::types::{Align, LayoutCompat, LayoutRequest, PageGeometry, ParagraphInput, RunInput};
use crate::units::{EMU_PER_PT, mm_tenths};

/// Число разделов, при котором договор занимает не меньше 100 страниц (проверяется тестом).
pub const SECTIONS_100_PAGES: usize = 100;

/// Простой детерминированный генератор (xorshift64*).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items.get(self.below(items.len())).copied().unwrap_or("")
    }
}

const HEADINGS: &[&str] = &[
    "ПРЕДМЕТ ДОГОВОРА",
    "ПРАВА И ОБЯЗАННОСТИ СТОРОН",
    "ЦЕНА ДОГОВОРА И ПОРЯДОК РАСЧЁТОВ",
    "ПОРЯДОК СДАЧИ И ПРИЁМКИ РАБОТ",
    "ОТВЕТСТВЕННОСТЬ СТОРОН",
    "ОБСТОЯТЕЛЬСТВА НЕПРЕОДОЛИМОЙ СИЛЫ",
    "ПОРЯДОК РАЗРЕШЕНИЯ СПОРОВ",
    "СРОК ДЕЙСТВИЯ ДОГОВОРА",
    "КОНФИДЕНЦИАЛЬНОСТЬ",
    "ЗАКЛЮЧИТЕЛЬНЫЕ ПОЛОЖЕНИЯ",
];

const WORDS: &[&str] = &[
    "Исполнитель",
    "Заказчик",
    "обязуется",
    "в",
    "срок",
    "не",
    "позднее",
    "выполнить",
    "работы",
    "по",
    "настоящему",
    "Договору",
    "и",
    "передать",
    "результат",
    "с",
    "соблюдением",
    "требований",
    "законодательства",
    "Российской",
    "Федерации",
    "к",
    "качеству",
    "услуг",
    "на",
    "условиях",
    "предусмотренных",
    "приложением",
    "сторон",
    "течение",
    "рабочих",
    "дней",
    "со",
    "дня",
    "получения",
    "письменного",
    "уведомления",
    "о",
    "необходимости",
    "устранения",
    "недостатков",
    "оплата",
    "производится",
    "путём",
    "перечисления",
    "денежных",
    "средств",
    "расчётный",
    "счёт",
    "указанный",
    "разделе",
    "административно-хозяйственной",
    "высококвалифицированный",
    "персонал",
    "документации",
    "согласованной",
    "акта",
    "сдачи-приёмки",
    "оказанных",
    "надлежащим",
    "образом",
    "уполномоченным",
    "представителем",
    "при",
    "этом",
    "если",
    "иное",
    "установлено",
    "дополнительным",
    "соглашением",
];

const INSERTS: &[&str] = &[
    "3\u{00A0}500\u{00A0}000 (три миллиона пятьсот тысяч) рублей 00 копеек",
    "№\u{00A0}01-09/Д от 01.09.2026",
    "«Об утверждении порядка»",
    "„внутренние“ документы",
    "– в редакции, действующей на дату подписания, –",
    "(1,5\u{00A0}%)",
    "§\u{00A0}5",
    "пред\u{00AD}усмот\u{00AD}рен\u{00AD}ных",
    "ООО\u{00A0}«Пример»",
    "ИНН\u{00A0}0000000000",
    "— если иное не согласовано",
    "с 01.01.2027 по 31.12.2027",
];

fn run(text: String, family: &str, size_half_pt: u16, bold: bool, italic: bool) -> RunInput {
    RunInput {
        text,
        font_family: family.to_owned(),
        size_half_pt,
        bold,
        italic,
    }
}

fn sentence(rng: &mut Rng) -> String {
    let n = 8 + rng.below(18);
    let mut words: Vec<String> = Vec::with_capacity(n + 2);
    for i in 0..n {
        let w = if rng.below(9) == 0 {
            rng.pick(INSERTS)
        } else {
            rng.pick(WORDS)
        };
        if i == 0 {
            let mut chars = w.chars();
            let first: String = chars
                .next()
                .map(|c| c.to_uppercase().collect())
                .unwrap_or_default();
            words.push(first + chars.as_str());
        } else {
            words.push(w.to_owned());
        }
    }
    let end = if rng.below(6) == 0 { ";" } else { "." };
    words.join(" ") + end
}

fn paragraph_id(n: usize) -> String {
    format!("00000000-0000-4000-8000-{n:012x}")
}

/// Синтетический договор из `sections` разделов (детерминированный по `seed`).
pub fn synthetic_contract(sections: usize, seed: u64) -> LayoutRequest {
    let mut rng = Rng(seed | 1);
    let mut paragraphs = Vec::new();
    let mut n = 0usize;
    let mut next_id = || {
        n += 1;
        paragraph_id(n)
    };
    const SIZES: [u16; 3] = [24, 26, 28]; // 12, 13, 14 пт
    const SPACINGS: [u16; 3] = [240, 276, 360]; // 1,0; 1,15; 1,5
    let indent = mm_tenths(125); // 1,25 см (ТЗ 9)
    let pt = |v: i64| (v * EMU_PER_PT) as i32;

    paragraphs.push(ParagraphInput {
        id: next_id(),
        runs: vec![run(
            "ДОГОВОР №\u{00A0}01-09/Д".to_owned(),
            "Times New Roman",
            28,
            true,
            false,
        )],
        align: Align::Center,
        first_line_indent_emu: 0,
        line_spacing240: 240,
        space_before_emu: 0,
        space_after_emu: pt(12),
    });

    for s in 1..=sections {
        let size = SIZES[s % SIZES.len()];
        let spacing = SPACINGS[(s / 3) % SPACINGS.len()];
        let heading = HEADINGS[(s - 1) % HEADINGS.len()];
        paragraphs.push(ParagraphInput {
            id: next_id(),
            runs: vec![run(
                format!("{s}. {heading}"),
                "Times New Roman",
                size,
                true,
                false,
            )],
            align: Align::Center,
            first_line_indent_emu: 0,
            line_spacing240: spacing,
            space_before_emu: pt(12),
            space_after_emu: pt(6),
        });
        let items = 4 + rng.below(5);
        for i in 1..=items {
            let mut runs = vec![run(
                format!("{s}.{i}.\u{00A0}"),
                "Times New Roman",
                size,
                false,
                false,
            )];
            let sentences = 1 + rng.below(4);
            for _ in 0..sentences {
                let text = sentence(&mut rng) + " ";
                match rng.below(7) {
                    0 => runs.push(run(text, "Times New Roman", size, true, false)),
                    1 => runs.push(run(text, "Times New Roman", size, false, true)),
                    2 => {
                        // Жирное слово внутри предложения.
                        let mut parts = text.splitn(3, ' ');
                        let a = parts.next().unwrap_or("").to_owned();
                        let b = parts.next().unwrap_or("").to_owned();
                        let c = parts.next().unwrap_or("").to_owned();
                        runs.push(run(a + " ", "Times New Roman", size, false, false));
                        runs.push(run(b, "Times New Roman", size, true, true));
                        runs.push(run(
                            " ".to_owned() + &c,
                            "Times New Roman",
                            size,
                            false,
                            false,
                        ));
                    }
                    _ => runs.push(run(text, "Times New Roman", size, false, false)),
                }
            }
            if let Some(last) = runs.last_mut() {
                let trimmed = last.text.trim_end().len();
                last.text.truncate(trimmed);
            }
            let align = match rng.below(12) {
                0 => Align::Left,
                1 => Align::Right,
                _ => Align::Justify,
            };
            paragraphs.push(ParagraphInput {
                id: next_id(),
                runs,
                align,
                first_line_indent_emu: indent,
                line_spacing240: spacing,
                space_before_emu: 0,
                space_after_emu: 0,
            });
        }
        if s % 7 == 0 {
            // Примечание шрифтом Arial (подстановка Liberation Sans) и пустой абзац.
            paragraphs.push(ParagraphInput {
                id: next_id(),
                runs: vec![run(
                    "Примечание: сведения приведены для примера и не относятся к реальным лицам."
                        .to_owned(),
                    "Arial",
                    20,
                    false,
                    true,
                )],
                align: Align::Left,
                first_line_indent_emu: 0,
                line_spacing240: 240,
                space_before_emu: pt(6),
                space_after_emu: pt(6),
            });
            paragraphs.push(ParagraphInput {
                id: next_id(),
                runs: Vec::new(),
                align: Align::Left,
                first_line_indent_emu: 0,
                line_spacing240: 240,
                space_before_emu: 0,
                space_after_emu: 0,
            });
        }
    }

    paragraphs.push(ParagraphInput {
        id: next_id(),
        runs: vec![run(
            "Генеральный директор\u{00A0}\u{00A0}\u{00A0}подпись\u{00A0}\u{00A0}\u{00A0}И.И.\u{00A0}Иванов".to_owned(),
            "Times New Roman",
            28,
            false,
            false,
        )],
        align: Align::Right,
        first_line_indent_emu: 0,
        line_spacing240: 240,
        space_before_emu: pt(24),
        space_after_emu: 0,
    });

    LayoutRequest {
        geometry: PageGeometry::gost_a4(),
        paragraphs,
        compat: LayoutCompat::default(),
    }
}
