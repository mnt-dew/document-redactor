//! Формирование глифов (shaping) через `rustybuzz` с выключенными кернингом и лигатурами
//! (ADR-0001 п. 2: как по умолчанию в Word и как `font-kerning: none;
//! font-variant-ligatures: none` в интерфейсе).

use rustybuzz::ttf_parser::Tag;
use rustybuzz::{Direction, Feature, Script, ShapePlan, UnicodeBuffer};

use crate::LayoutError;
use crate::fonts::{FaceId, FontSet};
use crate::units::{half_pt_to_emu, units_to_emu};

/// Отключённые возможности OpenType: кернинг, обычные/контекстные/дискреционные/исторические
/// лигатуры и контекстные альтернативы (`font-variant-ligatures: none` отключает и `calt`).
const DISABLED_FEATURES: [&[u8; 4]; 6] = [b"kern", b"liga", b"clig", b"calt", b"dlig", b"hlig"];

/// Кластер глифов: минимальная неделимая единица текста при переносе строк.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Cluster {
    /// Смещение начала кластера в тексте абзаца, байты UTF-8.
    pub byte: u32,
    /// Индекс стиля (начертание + кегль) в таблице стилей абзаца.
    pub style: u16,
    /// Сумма advance width глифов кластера, единицы шрифта.
    pub units: i32,
    /// Первый символ кластера.
    pub ch: char,
}

/// Начертание и кегль отрезка текста.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct StyleKey {
    pub face: FaceId,
    pub size_emu: i64,
}

/// Формирователь глифов с кэшем планов (план строится один раз на начертание и письменность).
pub(crate) struct Shaper<'f> {
    fonts: &'f FontSet,
    features: Vec<Feature>,
    plans: Vec<(FaceId, Script, ShapePlan)>,
    buffer: Option<UnicodeBuffer>,
}

impl<'f> Shaper<'f> {
    pub(crate) fn new(fonts: &'f FontSet) -> Self {
        let features = DISABLED_FEATURES
            .iter()
            .map(|t| Feature::new(Tag::from_bytes(t), 0, ..))
            .collect();
        Self {
            fonts,
            features,
            plans: Vec::new(),
            buffer: None,
        }
    }

    /// Формирует глифы для `text` (часть абзаца, начинающаяся с байта `base`) и добавляет
    /// кластеры в `out`.
    pub(crate) fn shape(
        &mut self,
        face_id: FaceId,
        style: u16,
        text: &str,
        base: u32,
        out: &mut Vec<Cluster>,
    ) -> Result<(), LayoutError> {
        if text.is_empty() {
            return Ok(());
        }
        let glyphs = self.glyph_buffer(face_id, text)?;
        let infos = glyphs.glyph_infos();
        let positions = glyphs.glyph_positions();
        let mut current: Option<(u32, i32)> = None;
        let mut push = |cluster: u32, units: i32| -> Result<(), LayoutError> {
            let ch = text
                .get(cluster as usize..)
                .and_then(|s| s.chars().next())
                .ok_or_else(|| LayoutError::Internal("кластер вне текста".to_owned()))?;
            let byte = base
                .checked_add(cluster)
                .ok_or_else(|| LayoutError::Internal("переполнение смещения".to_owned()))?;
            out.push(Cluster {
                byte,
                style,
                units,
                ch,
            });
            Ok(())
        };
        for (info, pos) in infos.iter().zip(positions) {
            match current {
                Some((c, units)) if c == info.cluster => {
                    current = Some((c, units.saturating_add(pos.x_advance)));
                }
                Some((c, units)) => {
                    push(c, units)?;
                    current = Some((info.cluster, pos.x_advance));
                }
                None => current = Some((info.cluster, pos.x_advance)),
            }
        }
        if let Some((c, units)) = current {
            push(c, units)?;
        }
        self.buffer = Some(glyphs.clear());
        Ok(())
    }

    /// Те же глифы, что видит [`Shaper::shape`], но по одному: `(кластер — байт в `text`,
    /// номер глифа, advance width в единицах шрифта)`. Для вывода результата раскладки
    /// (PDF, S0-24).
    pub(crate) fn shape_glyphs(
        &mut self,
        face_id: FaceId,
        text: &str,
        out: &mut Vec<(u32, u16, i32)>,
    ) -> Result<(), LayoutError> {
        if text.is_empty() {
            return Ok(());
        }
        let glyphs = self.glyph_buffer(face_id, text)?;
        for (info, pos) in glyphs.glyph_infos().iter().zip(glyphs.glyph_positions()) {
            let gid = u16::try_from(info.glyph_id)
                .map_err(|_| LayoutError::Font("номер глифа вне диапазона".to_owned()))?;
            out.push((info.cluster, gid, pos.x_advance));
        }
        self.buffer = Some(glyphs.clear());
        Ok(())
    }

    /// Shaping отрезка текста одним начертанием (план — из кэша).
    fn glyph_buffer(
        &mut self,
        face_id: FaceId,
        text: &str,
    ) -> Result<rustybuzz::GlyphBuffer, LayoutError> {
        let loaded = self
            .fonts
            .face(face_id)
            .ok_or_else(|| LayoutError::Font("нет начертания".to_owned()))?;
        let mut buf = self.buffer.take().unwrap_or_default();
        buf.push_str(text);
        buf.set_direction(Direction::LeftToRight);
        buf.guess_segment_properties();
        let script = buf.script();

        let plan_index = match self
            .plans
            .iter()
            .position(|(f, s, _)| *f == face_id && *s == script)
        {
            Some(i) => i,
            None => {
                let plan = ShapePlan::new(
                    &loaded.face,
                    Direction::LeftToRight,
                    Some(script),
                    None,
                    &self.features,
                );
                self.plans.push((face_id, script, plan));
                self.plans.len() - 1
            }
        };
        let plan = &self
            .plans
            .get(plan_index)
            .ok_or_else(|| LayoutError::Internal("нет плана shaping".to_owned()))?
            .2;
        Ok(rustybuzz::shape_with_plan(&loaded.face, plan, buf))
    }
}

/// Результат измерения строки одним шрифтом (для тестов и диагностики).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Measured {
    /// Имя файла шрифта раскладки.
    pub face_file: &'static str,
    pub units_per_em: u16,
    /// Advance width по кластерам, единицы шрифта.
    pub cluster_units: Vec<i32>,
    /// Сумма advance width, единицы шрифта.
    pub total_units: i64,
    /// Ширина в EMU: одно деление на отрезок, округление вниз (ADR-0001 п. 3).
    pub width_emu: i64,
}

/// Измеряет ширину строки, набранной одним шрифтом (без переноса).
pub fn measure(
    fonts: &FontSet,
    text: &str,
    family: &str,
    size_half_pt: u16,
    bold: bool,
    italic: bool,
) -> Result<Measured, LayoutError> {
    let resolved = fonts.resolve(family, bold, italic);
    let metrics = fonts
        .metrics(resolved.face)
        .ok_or_else(|| LayoutError::Font("нет начертания".to_owned()))?;
    let mut shaper = Shaper::new(fonts);
    let mut clusters = Vec::new();
    shaper.shape(resolved.face, 0, text, 0, &mut clusters)?;
    let cluster_units: Vec<i32> = clusters.iter().map(|c| c.units).collect();
    let total_units: i64 = cluster_units.iter().map(|&u| i64::from(u)).sum();
    Ok(Measured {
        face_file: fonts.file_name(resolved.face).unwrap_or(""),
        units_per_em: metrics.units_per_em,
        cluster_units,
        total_units,
        width_emu: units_to_emu(
            total_units,
            half_pt_to_emu(size_half_pt),
            metrics.units_per_em,
        ),
    })
}
