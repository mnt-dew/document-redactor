# P-5 (RISK-5): метрики шрифтов-кандидатов и выбор замены Times New Roman

- Задача: S0-34 (план этапа 0). Решение: ADR-0002. Дата: 12.12.2026.
- Машина сравнения: Windows 11, системные шрифты Microsoft из `C:\Windows\Fonts` (Times New Roman 7.13, Arial 7.07, Courier New 6.95).
- Утилита: `tools/font-metrics` (Rust, `ttf-parser` 0.25.1).

## Итог

1. **PT Astra Serif 1.003 и Liberation Serif 2.1.5 оба совпадают с Times New Roman полностью**: 0 расхождений advance width на рабочем наборе (175 символов) во всех четырёх начертаниях; единицы на кегль (UPM = 2048) и вертикальные метрики (`hhea`, `OS/2 win*`, `OS/2 typo*`) тоже совпадают точно, то есть одинакова и высота строки.
2. **Выбран PT Astra Serif** по правилу ADR-0002, п. 2 («если оба проходят — PT Astra Serif»). Дополнительный довод: в PT Astra Serif есть знак рубля ₽ (U+20BD) с той же шириной, что у Times New Roman, в Liberation Serif его нет.
3. **Liberation Sans 2.1.5 = Arial** и **Liberation Mono 2.1.5 = Courier New**: 0 расхождений, вертикальные метрики совпадают.
4. Противоречий с ADR-0002 нет. ADR переведён в статус «Принято».

## Метод

- Рабочий набор (ADR-0002, п. 2): ASCII U+0020…U+007E (латиница, цифры, знаки), кириллица U+0410…U+044F, Ё/ё, неразрывный пробел U+00A0, мягкий перенос U+00AD, « » „ “ ” ‘ ’ – — … № §. Всего 175 символов.
- Для каждого символа берётся глиф по `cmap` и его `advance width` из `hmtx`. Ширины считаются равными, если совпадают в долях кегля точно: `a_кандидат · UPM_эталон = a_эталон · UPM_кандидат` (целые числа, без округления). Кернинг и лигатуры не учитываются: по ADR-0001 они выключены и в ядре, и в интерфейсе.
- Колонка «Строка-образец» — разница ширины обезличенной строки из договора (155 символов, с «», №, тире и числами) при 14 пт, в EMU.
- Расширенный набор (°, ±, ×, ₽, ‰, U+2011 и др.) приведён только для сведения.
- Шрифты Microsoft в репозиторий не попадают. Из них извлечены только таблицы ширин рабочего и расширенного набора и SHA-256 исходных файлов: `tools/font-metrics/reference/*.json`. По этим таблицам тест `cargo test -p rdk-tool-font-metrics` проверяет поставляемые шрифты на любой ОС, без Times New Roman.

## Как воспроизвести

```powershell
# 1. Таблицы ширин эталона (только на Windows с системными шрифтами Microsoft)
cargo run -p rdk-tool-font-metrics -- extract --system-fonts C:\Windows\Fonts --out tools\font-metrics\reference
# 2. Сравнение: каталог с файлами кандидатов (PTAstraSerif-*.ttf, LiberationSerif-*.ttf, LiberationSans-*.ttf, LiberationMono-*.ttf)
cargo run -p rdk-tool-font-metrics -- compare --reference tools\font-metrics\reference --candidates <каталог> --report отчёт.md
# 3. Проверка поставляемых шрифтов (любая ОС)
cargo test -p rdk-tool-font-metrics
```

## Источники кандидатов

- **PT Astra Serif 1.003** — пакет `fonts-pt-astra_1.003_all.deb` из официального репозитория Astra Linux 1.7 (`download.astralinux.ru`), SHA-256 пакета `878fc79e…af62c1` совпадает с индексом `Packages.gz` репозитория. На paratype.ru архив выдаётся только после входа в учётную запись, поэтому он не использовался. Лицензия — SIL OFL 1.1 (таблица `name` шрифта и файл `copyright` пакета).
- **Liberation 2.1.5** — архив `liberation-fonts-ttf-2.1.5.tar.gz` из выпуска `2.1.5` на github.com/liberationfonts, SHA-256 `7191c669…8f25d0`. Лицензия — SIL OFL 1.1.

Подробности, хэши всех файлов и лицензии — в `assets/fonts/LICENSES.md`.

## Замечания для следующих этапов

- **U+2011 (неразрывный дефис)** — в PT Astra Serif шире, чем в Times New Roman (870 против 682 единиц из 2048). В рабочий набор символ не входит. Word хранит неразрывный дефис как элемент `w:noBreakHyphen`, а не как символ; при импорте DOCX (этап 1) его нужно раскладывать с шириной обычного дефиса U+002D (682) — тогда расхождения нет. Записать в план этапа 1/2.
- Символов U+2009, U+2010, U+202F, U+2032, U+2033 в PT Astra Serif нет (в Times New Roman есть). Для них при раскладке нужна подстановка (U+2010 → U+002D; тонкие пробелы → ширина эталона) — вопрос этапа 2.
- Сверка файлов из пакета Astra с архивом на сайте ParaType не проводилась (нужна учётная запись); версия в `name` одинаковая — 1.003.

## Права встраивания (OS/2 fsType) и последствия для IO-7, IO-8

| Файл | fsType | Значение |
|---|---:|---|
| PTAstraSerif-Regular.ttf, PTAstraSerif-Italic.ttf | 0x0004 | Preview & Print: документ со встроенным шрифтом можно только просматривать и печатать |
| PTAstraSerif-Bold.ttf, PTAstraSerif-BoldItalic.ttf | 0x0000 | Installable: без ограничений |
| Liberation Sans, Liberation Mono, Liberation Serif (все начертания) | 0x0000 | Installable |

Флаги «No subsetting» и «Bitmap only» не выставлены, то есть встраивание подмножеством не запрещено. Юридически действует лицензия OFL 1.1: она прямо разрешает встраивать шрифт в документы. `fsType` — технический флаг, который учитывают программы.

- **IO-8 (PDF, печать).** Встраивать в PDF подмножество шрифта (S0-24) можно: PDF — документ «для просмотра и печати», это ровно то, что разрешает уровень Preview & Print. Acrobat и другие программы, которые учитывают `fsType`, откроют такой PDF без ограничений. Для PDF/A ограничений тоже нет: значение 4 допускает встраивание.
- **IO-7 (DOCX).** По ADR-0002 п. 4 в .docx остаётся имя «Times New Roman», шрифты в файл не встраиваются, поэтому `fsType` на экспорт не влияет. Если когда-нибудь понадобится встраивать шрифты в DOCX (`w:embedTrueTypeFonts`), Word увидит у PT Astra Serif Regular и Italic значение 4 и откроет документ **только для чтения** на компьютере, где шрифт не установлен. Поэтому PT Astra Serif в DOCX не встраивать. Изменить `fsType` OFL позволяет только с переименованием шрифта (зарезервированное имя «PT Astra Serif»).
- Для S0-24: при встраивании нужно сохранить исходное значение `fsType` в подмножестве шрифта, а не обнулять его.

## Подлинность источника PT Astra Serif

- SHA-256 пакета совпадает с индексом `Packages.gz`, а SHA-256 `Packages.gz` (`615cefc8…995ec6`) — с файлом `Release` репозитория Astra 1.7 (от 11.06.2021).
- **Подпись `Release.gpg` не проверена.** Ключ подписи — `7A7A24A559D1F7A9C9FA1F9A7DB1E284F89C2962`, на публичных серверах ключей его нет (keyserver.ubuntu.com и keys.openpgp.org отвечают 404), файла `InRelease` нет. Проверку можно закончить с ключом из установленной Astra Linux (`/etc/apt/trusted.gpg.d` или пакет `astra-archive-keyring`), например у IT-службы заказчика.
## Данные (вывод утилиты)

<!-- Сгенерировано: cargo run -p rdk-tool-font-metrics -- compare … -->

### Сводка (рабочий набор: 175 символов)

| Эталон | Кандидат | Начертание | Проверено | Нет в кандидате | Расхождений ширин | Макс. |Δ| при 14 пт, EMU | Строка-образец: Δ при 14 пт, EMU |
|---|---|---|---:|---:|---:|---:|---:|
| Times New Roman | PTAstraSerif | обычный | 175 | 0 | 0 | 0 | 0 |
| Times New Roman | PTAstraSerif | жирный | 175 | 0 | 0 | 0 | 0 |
| Times New Roman | PTAstraSerif | курсив | 175 | 0 | 0 | 0 | 0 |
| Times New Roman | PTAstraSerif | жирный курсив | 175 | 0 | 0 | 0 | 0 |
| Times New Roman | LiberationSerif | обычный | 175 | 0 | 0 | 0 | 0 |
| Times New Roman | LiberationSerif | жирный | 175 | 0 | 0 | 0 | 0 |
| Times New Roman | LiberationSerif | курсив | 175 | 0 | 0 | 0 | 0 |
| Times New Roman | LiberationSerif | жирный курсив | 175 | 0 | 0 | 0 | 0 |
| Arial | LiberationSans | обычный | 175 | 0 | 0 | 0 | 0 |
| Arial | LiberationSans | жирный | 175 | 0 | 0 | 0 | 0 |
| Arial | LiberationSans | курсив | 175 | 0 | 0 | 0 | 0 |
| Arial | LiberationSans | жирный курсив | 175 | 0 | 0 | 0 | 0 |
| Courier New | LiberationMono | обычный | 175 | 0 | 0 | 0 | 0 |
| Courier New | LiberationMono | жирный | 175 | 0 | 0 | 0 | 0 |
| Courier New | LiberationMono | курсив | 175 | 0 | 0 | 0 | 0 |
| Courier New | LiberationMono | жирный курсив | 175 | 0 | 0 | 0 | 0 |

### Вертикальные метрики (в долях кегля ×1000; влияют на высоту строки)

| Шрифт | Начертание | UPM | hhea asc/desc/gap | win asc/desc | typo asc/desc/gap |
|---|---|---:|---|---|---|
| Times New Roman | обычный | 2048 | 891/-216/42 | 891/216 | 693/-215/149 |
| Times New Roman | жирный | 2048 | 891/-216/42 | 891/216 | 677/-215/149 |
| Times New Roman | курсив | 2048 | 891/-216/42 | 891/216 | 694/-215/149 |
| Times New Roman | жирный курсив | 2048 | 891/-216/42 | 891/216 | 677/-215/149 |
| PTAstraSerif | обычный | 2048 | 891/-216/42 | 891/216 | 693/-215/149 |
| PTAstraSerif | жирный | 2048 | 891/-216/42 | 891/216 | 677/-215/149 |
| PTAstraSerif | курсив | 2048 | 891/-216/42 | 891/216 | 694/-215/149 |
| PTAstraSerif | жирный курсив | 2048 | 891/-216/42 | 891/216 | 677/-215/149 |
| LiberationSerif | обычный | 2048 | 891/-216/42 | 891/216 | 693/-215/149 |
| LiberationSerif | жирный | 2048 | 891/-216/42 | 891/216 | 677/-215/149 |
| LiberationSerif | курсив | 2048 | 891/-216/42 | 891/216 | 694/-215/149 |
| LiberationSerif | жирный курсив | 2048 | 891/-216/42 | 891/216 | 677/-215/149 |
| Arial | обычный | 2048 | 905/-211/32 | 905/211 | 728/-210/149 |
| Arial | жирный | 2048 | 905/-211/32 | 905/211 | 728/-210/149 |
| Arial | курсив | 2048 | 905/-211/32 | 905/211 | 728/-207/149 |
| Arial | жирный курсив | 2048 | 905/-211/32 | 905/211 | 728/-210/149 |
| LiberationSans | обычный | 2048 | 905/-211/32 | 905/211 | 728/-210/149 |
| LiberationSans | жирный | 2048 | 905/-211/32 | 905/211 | 728/-210/149 |
| LiberationSans | курсив | 2048 | 905/-211/32 | 905/211 | 728/-207/149 |
| LiberationSans | жирный курсив | 2048 | 905/-211/32 | 905/211 | 728/-210/149 |
| Courier New | обычный | 2048 | 832/-300/0 | 832/300 | 612/-188/0 |
| Courier New | жирный | 2048 | 832/-300/0 | 832/300 | 633/-208/0 |
| Courier New | курсив | 2048 | 832/-300/0 | 832/300 | 612/-188/0 |
| Courier New | жирный курсив | 2048 | 832/-300/0 | 832/300 | 633/-208/0 |
| LiberationMono | обычный | 2048 | 832/-300/0 | 832/300 | 612/-188/0 |
| LiberationMono | жирный | 2048 | 832/-300/0 | 832/300 | 633/-208/0 |
| LiberationMono | курсив | 2048 | 832/-300/0 | 832/300 | 612/-188/0 |
| LiberationMono | жирный курсив | 2048 | 832/-300/0 | 832/300 | 633/-208/0 |

### Расхождения по символам (рабочий набор)


### Расширенный набор (для сведения, не критерий приёмки)

| Эталон | Кандидат | Начертание | Нет в эталоне | Нет в кандидате | Расхождения ширин |
|---|---|---|---|---|---|
| Times New Roman | PTAstraSerif | обычный | — | THSP (U+2009), ‐ (U+2010), NNBSP (U+202F), ′ (U+2032), ″ (U+2033) | NBHY (U+2011): 682 → 870 ед. |
| Times New Roman | PTAstraSerif | жирный | — | THSP (U+2009), ‐ (U+2010), NNBSP (U+202F), ′ (U+2032), ″ (U+2033) | NBHY (U+2011): 682 → 801 ед. |
| Times New Roman | PTAstraSerif | курсив | — | THSP (U+2009), ‐ (U+2010), NNBSP (U+202F), ′ (U+2032), ″ (U+2033) | NBHY (U+2011): 682 → 870 ед. |
| Times New Roman | PTAstraSerif | жирный курсив | — | THSP (U+2009), ‐ (U+2010), NNBSP (U+202F), ′ (U+2032), ″ (U+2033) | NBHY (U+2011): 682 → 801 ед. |
| Times New Roman | LiberationSerif | обычный | — | NBHY (U+2011), ₽ (U+20BD) | — |
| Times New Roman | LiberationSerif | жирный | — | NBHY (U+2011), ₽ (U+20BD) | — |
| Times New Roman | LiberationSerif | курсив | — | NBHY (U+2011), ₽ (U+20BD) | — |
| Times New Roman | LiberationSerif | жирный курсив | — | NBHY (U+2011), ₽ (U+20BD) | — |
| Arial | LiberationSans | обычный | ‐ (U+2010), NBHY (U+2011) | ₽ (U+20BD) | — |
| Arial | LiberationSans | жирный | ‐ (U+2010), NBHY (U+2011) | ₽ (U+20BD) | — |
| Arial | LiberationSans | курсив | ‐ (U+2010), NBHY (U+2011) | ₽ (U+20BD) | — |
| Arial | LiberationSans | жирный курсив | ‐ (U+2010), NBHY (U+2011) | ₽ (U+20BD) | — |
| Courier New | LiberationMono | обычный | THSP (U+2009), ‐ (U+2010), NBHY (U+2011), NNBSP (U+202F) | ₽ (U+20BD) | — |
| Courier New | LiberationMono | жирный | THSP (U+2009), ‐ (U+2010), NBHY (U+2011), NNBSP (U+202F) | ₽ (U+20BD) | — |
| Courier New | LiberationMono | курсив | THSP (U+2009), ‐ (U+2010), NBHY (U+2011), NNBSP (U+202F) | ₽ (U+20BD) | — |
| Courier New | LiberationMono | жирный курсив | THSP (U+2009), ‐ (U+2010), NBHY (U+2011), NNBSP (U+202F) | ₽ (U+20BD) | — |

### Файлы и SHA-256

| Файл | Версия (name ID 5) | UPM | SHA-256 |
|---|---|---:|---|
| times.ttf | Version 7.13 | 2048 | `0bf1b21b27b370039b60eca23d532c3fe3fb308750d8f13816db70a6cb666804` |
| timesbd.ttf | Version 7.13 | 2048 | `cb8f85dedb0ab01792baad20da28d26773485ac9c21e112bb5c511a8b2001eee` |
| timesi.ttf | Version 7.13 | 2048 | `11e6aae7436a5f2442eada66493d1767c78dde02acedc0afa6e7d0afeb0f3a14` |
| timesbi.ttf | Version 7.13 | 2048 | `5d78b5c66ac8e9c3fc94bd4ead792e1127f5f3faa29f768ff9b599339afe95bf` |
| PTAstraSerif-Regular.ttf | Version 1.003 | 2048 | `de7889ec8571e9cf61d7468d9eef1518818ceec12febb784c8b74445e828ee49` |
| PTAstraSerif-Bold.ttf | Version 1.003 | 2048 | `be947d21b85d8a027abedb3d1fc90c3ca025214bdbc55cc4fedd480627dce64e` |
| PTAstraSerif-Italic.ttf | Version 1.003 | 2048 | `6eeff477deaefed910381ea0a36f60b5a8c014bbc2d984480430547370bc71dd` |
| PTAstraSerif-BoldItalic.ttf | Version 1.003 | 2048 | `0645df162402f685b3f518bd8d9c1ff54857bfd059606a4c48057ec409726941` |
| LiberationSerif-Regular.ttf | Version 2.1.5 | 2048 | `058ea80864aef09a23f45cbec2bb5400bc3dfbdea01c3f10538a21fcb497fb74` |
| LiberationSerif-Bold.ttf | Version 2.1.5 | 2048 | `d754ba427cfe0bca54ae052384baa8f842da5bd6550ad4da024ac441e7a7d5ce` |
| LiberationSerif-Italic.ttf | Version 2.1.5 | 2048 | `0e3dea9f8d613e006ccfa62201f33e265d19167bd0907725c3e145368b04fc2e` |
| LiberationSerif-BoldItalic.ttf | Version 2.1.5 | 2048 | `f17db8af71e24d2066b587546021d4f0b296be389512b658dec3c09affeb11a7` |
| arial.ttf | Version 7.07 | 2048 | `edfbd22a3d088fc2f5d7c79b8c9c732df6dc878a60f0a80be0f92a3c7a634404` |
| arialbd.ttf | Version 7.07 | 2048 | `4d59199834e7439c67ea4949407639961060b21b173833f566eb60ac6fd8f5af` |
| ariali.ttf | Version 7.07 | 2048 | `4487a06c1b8de98deb0cab2c04a876cbc8f31b7e397dc1f2b2021c0746321d7c` |
| arialbi.ttf | Version 7.07 | 2048 | `d68bdf8ebfe67a72e6db02b104e8062de5e75c358ba9bb7ef5d0e5c70272a1c5` |
| LiberationSans-Regular.ttf | Version 2.1.5 | 2048 | `76d04c18ea243f426b7de1f3ad208e927008f961dc5945e5aad352d0dfde8ee8` |
| LiberationSans-Bold.ttf | Version 2.1.5 | 2048 | `788abee4c806d660e8aee46689dd8540cd4bb98da03dcc9d171ce3efd99a9173` |
| LiberationSans-Italic.ttf | Version 2.1.5 | 2048 | `e5bae5c4cde31f22142753855f4f8fb86da6ff39955ed3c0a11248b0d16948b0` |
| LiberationSans-BoldItalic.ttf | Version 2.1.5 | 2048 | `698da70fc191cc5f33ad4d6d3fe830fe4624b898ea2e3169955928b7c491f1ee` |
| cour.ttf | Version 6.95 | 2048 | `e4a66a0259718d0c8f4b6e14319b4803ced45afbddf3abba8b8c3e2006856206` |
| courbd.ttf | Version 6.95 | 2048 | `11e629cef937cd08f942aa1bd994a71302dbe2819c72c6d4c183a623acbb421a` |
| couri.ttf | Version 6.95 | 2048 | `d82eeeb458f661d867f916d691fc6d3c53f8735fe4d5b04b54a5757321ee03e0` |
| courbi.ttf | Version 6.95 | 2048 | `2d61f452de49b57d9ef14ce8896bc1cd2ed8285c2e9fb2e73e78a4b23f91d308` |
| LiberationMono-Regular.ttf | Version 2.1.5 | 2048 | `f2b83c763e8afd21709333370bed4774337fae82267937e2b5aea7e2fbd922c1` |
| LiberationMono-Bold.ttf | Version 2.1.5 | 2048 | `bd62a0672d0b9b6710b01df434c80ad54fa5f0835207eb7b17b7a761463067bb` |
| LiberationMono-Italic.ttf | Version 2.1.5 | 2048 | `605c01c711b44480a7508d349dfbf3264e81fa43d69e61cfa7d10b86e764c4d1` |
| LiberationMono-BoldItalic.ttf | Version 2.1.5 | 2048 | `79451f3c09fe25116098853b7a2ca6e2436220ccc11af022979adbcf195be130` |

### Права (таблица `name` кандидатов, начертание «обычный»)

| Кандидат | Copyright (ID 0) | License (ID 13) | URL (ID 14) |
|---|---|---|---|
| PTAstraSerif | Copyright © 2016 JSC RPA RusBITech. All rights reserved. | Copyright © 2016, RPA RusBITech, (www.rusbitech.ru), with Reserved Font Name PT Astra Serif. This Font Software is licensed under the SIL Open Font License, Version 1.1. This license is available with a FAQ at: http://astralinux.ru/ofl.html | http://scripts.sil.org/OFL |
| LiberationSerif | Digitized data copyright (c) 2010 Google Corporation. Copyright (c) 2012 Red Hat, Inc. | Licensed under the SIL Open Font License, Version 1.1 | http://scripts.sil.org/OFL |
| LiberationSans | Digitized data copyright (c) 2010 Google Corporation.  Copyright (c) 2012 Red Hat, Inc. | Licensed under the SIL Open Font License, Version 1.1 | http://scripts.sil.org/OFL |
| LiberationMono | Digitized data copyright (c) 2010 Google Corporation. Copyright (c) 2012 Red Hat, Inc. | Licensed under the SIL Open Font License, Version 1.1 | http://scripts.sil.org/OFL |

### Права встраивания (OS/2 fsType)

| Файл | fsType | Значение |
|---|---:|---|
| PTAstraSerif-Regular.ttf | 0x0004 | Preview & Print (документ со шрифтом — только просмотр и печать) |
| PTAstraSerif-Bold.ttf | 0x0000 | Installable (без ограничений) |
| PTAstraSerif-Italic.ttf | 0x0004 | Preview & Print (документ со шрифтом — только просмотр и печать) |
| PTAstraSerif-BoldItalic.ttf | 0x0000 | Installable (без ограничений) |
| LiberationSerif-Regular.ttf | 0x0000 | Installable (без ограничений) |
| LiberationSerif-Bold.ttf | 0x0000 | Installable (без ограничений) |
| LiberationSerif-Italic.ttf | 0x0000 | Installable (без ограничений) |
| LiberationSerif-BoldItalic.ttf | 0x0000 | Installable (без ограничений) |
| LiberationSans-Regular.ttf | 0x0000 | Installable (без ограничений) |
| LiberationSans-Bold.ttf | 0x0000 | Installable (без ограничений) |
| LiberationSans-Italic.ttf | 0x0000 | Installable (без ограничений) |
| LiberationSans-BoldItalic.ttf | 0x0000 | Installable (без ограничений) |
| LiberationMono-Regular.ttf | 0x0000 | Installable (без ограничений) |
| LiberationMono-Bold.ttf | 0x0000 | Installable (без ограничений) |
| LiberationMono-Italic.ttf | 0x0000 | Installable (без ограничений) |
| LiberationMono-BoldItalic.ttf | 0x0000 | Installable (без ограничений) |
