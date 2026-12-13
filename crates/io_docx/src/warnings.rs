//! Единые предупреждения импорта (S1-13): сведение `OpcWarning`, `StyleWarning`,
//! `NumberingWarning` и счётчиков разбора содержимого к `ImportWarning` модели.

use std::collections::BTreeMap;

use rdk_model::{ImportWarning, ImportWarningCode};

use crate::numbering::{NumberingWarning, NumberingWarningCode};
use crate::opc::OpcWarning;
use crate::props::PropsReport;
use crate::styles::{StyleWarning, StyleWarningCode};

/// Накопитель предупреждений: по одному `ImportWarning` на код, порядок — по коду.
#[derive(Debug, Default)]
pub struct Warnings {
    counts: BTreeMap<ImportWarningCode, u32>,
}

impl Warnings {
    /// Прибавляет `n` случаев кода (0 — ничего).
    pub fn add(&mut self, code: ImportWarningCode, n: u32) {
        if n > 0 {
            let c = self.counts.entry(code).or_insert(0);
            *c = c.saturating_add(n);
        }
    }

    /// Один случай.
    pub fn one(&mut self, code: ImportWarningCode) {
        self.add(code, 1);
    }

    /// Есть ли уже предупреждение с таким кодом.
    #[must_use]
    pub fn has(&self, code: ImportWarningCode) -> bool {
        self.counts.contains_key(&code)
    }

    /// Счётчики разбора свойств (`pPr`, `rPr`, `sectPr`).
    pub fn props(&mut self, r: &PropsReport) {
        self.add(ImportWarningCode::PropsClamped, r.clamped);
        self.add(ImportWarningCode::BadValue, r.bad_values);
        self.add(ImportWarningCode::ThemeMissing, r.theme_missing);
        self.add(ImportWarningCode::FormatDropped, r.dropped);
    }

    /// Предупреждения пакета OPC.
    pub fn opc(&mut self, w: &[OpcWarning]) {
        for x in w {
            // Единственный код S1-10: `relationshipSkipped`.
            let code = match x.code {
                "relationshipSkipped" => ImportWarningCode::RelationshipSkipped,
                _ => ImportWarningCode::UnknownContentDropped,
            };
            self.one(code);
        }
    }

    /// Предупреждения чтения стилей.
    pub fn styles(&mut self, w: &[StyleWarning]) {
        for x in w {
            use ImportWarningCode as I;
            use StyleWarningCode as S;
            let code = match x.code {
                S::PropsClamped => I::PropsClamped,
                S::BadValue => I::BadValue,
                S::StyleCycle => I::StyleCycle,
                S::StyleDuplicate => I::StyleDuplicate,
                S::StyleLimit => I::StyleLimit,
                S::StyleIdInvalid => I::StyleIdInvalid,
                S::BasedOnInvalid => I::BasedOnInvalid,
                S::ThemeMissing => I::ThemeMissing,
                S::FormatDropped => I::FormatDropped,
            };
            self.add(code, x.count);
        }
    }

    /// Предупреждения нумерации (чтение и отрисовка).
    pub fn numbering(&mut self, w: &[NumberingWarning]) {
        for x in w {
            use ImportWarningCode as I;
            use NumberingWarningCode as N;
            let code = match x.code {
                N::NumberFormatUnsupported => I::NumberFormatUnsupported,
                N::NumberFallback => I::NumberFallback,
                N::NumberingLimit => I::NumberingLimit,
                N::NumStyleLinkCycle => I::NumStyleLinkCycle,
                N::NumStyleLinkMissing => I::NumStyleLinkMissing,
                N::NumberingDuplicate => I::NumberingDuplicate,
                N::NumMissing => I::NumMissing,
                N::LevelMissing => I::LevelMissing,
                N::IlvlOutOfRange => I::IlvlOutOfRange,
            };
            self.add(code, x.count);
        }
    }

    /// Итог: по одному предупреждению на код.
    #[must_use]
    pub fn finish(self) -> Vec<ImportWarning> {
        self.counts
            .into_iter()
            .map(|(code, count)| ImportWarning {
                code,
                count,
                ce_id: None,
            })
            .collect()
    }
}
