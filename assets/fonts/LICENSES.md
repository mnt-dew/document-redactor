# Поставляемые шрифты: источники и лицензии

Основание: ADR-0002, план этапа 0 (S0-34), отчёт `docs/research/fonts.md`.

`cargo-deny` проверяет только Rust-зависимости, поэтому лицензии шрифтов фиксируются здесь вручную (ADR-0002, «Последствия»). При любой замене файла шрифта нужно обновить этот файл, `docs/research/fonts.md` и снимки `crates/layout` (меняется `fontSetHash`).

Шрифты Microsoft (Times New Roman, Arial, Courier New) в репозиторий и в поставку **не входят**: в `tools/font-metrics/reference/` лежат только таблицы ширин рабочего набора и SHA-256 исходных файлов.

## PT Astra Serif 1.003

- Правообладатель: АО «НПО РусБИТех» (© 2016), разработчик — ParaType. Зарезервированное имя шрифта: «PT Astra Serif».
- Лицензия: **SIL Open Font License 1.1** — текст в [`OFL-PTAstraSerif.txt`](OFL-PTAstraSerif.txt). Строка о правах взята из таблицы `name` (ID 0 и 13) самих файлов.
- Источник: официальный репозиторий Astra Linux — пакет `fonts-pt-astra` 1.003 (исходный пакет `fonts-pt` 1.0.6):
  `https://download.astralinux.ru/astra/stable/1.7_x86-64/repository-main/pool/main/f/fonts-pt/fonts-pt-astra_1.003_all.deb`
  - SHA-256 пакета: `878fc79e75bf5a529dfbb40351ec684147365d853ba4ecb459219dbc51af62c1` — совпадает с полем `SHA256` индекса `dists/1.7_x86-64/main/binary-amd64/Packages.gz` того же репозитория;
  - лицензия в `usr/share/doc/fonts-pt-astra/copyright` пакета: «Files: PTAstra/*.ttf … License: SIL Open Font License, Version 1.1».
- Подлинность пакета:
  - цепочка хэшей проверена: SHA-256 `Packages.gz` (`615cefc8…995ec6`) совпадает с записью в файле `dists/1.7_x86-64/Release` (Date: 11.06.2021), SHA-256 пакета совпадает с `Packages.gz`;
  - **подпись `Release.gpg` не проверена**: она сделана ключом `7A7A 24A5 59D1 F7A9 C9FA 1F9A 7DB1 E284 F89C 2962`, а этого открытого ключа нет на публичных серверах (keyserver.ubuntu.com, keys.openpgp.org — ответ 404). Файла `InRelease` в репозитории нет. Ключ входит в пакет `astra-archive-keyring` того же репозитория, но такая проверка не была бы независимой. Нужен ключ от Astra (РусБИТех) или от IT-службы заказчика с установленной Astra Linux;
  - загрузка шла по HTTPS с `download.astralinux.ru`.
- Права встраивания (OS/2 `fsType`): у PTAstraSerif-Regular и -Italic — `0x0004` (Preview & Print), у -Bold и -BoldItalic — `0x0000`. Лицензия OFL встраивание разрешает; последствия — в `docs/research/fonts.md`. Менять `fsType` в файлах нельзя без смены имени шрифта (изменённая версия не может называться «PT Astra Serif»).
- Почему не сайт ParaType: на paratype.ru архив выдаётся только после входа в учётную запись. Файлы в пакете Astra — те же шрифты версии 1.003 (сверка с архивом ParaType — открытый вопрос, см. отчёт).

| Файл | SHA-256 |
|---|---|
| PTAstraSerif-Regular.ttf | `de7889ec8571e9cf61d7468d9eef1518818ceec12febb784c8b74445e828ee49` |
| PTAstraSerif-Bold.ttf | `be947d21b85d8a027abedb3d1fc90c3ca025214bdbc55cc4fedd480627dce64e` |
| PTAstraSerif-Italic.ttf | `6eeff477deaefed910381ea0a36f60b5a8c014bbc2d984480430547370bc71dd` |
| PTAstraSerif-BoldItalic.ttf | `0645df162402f685b3f518bd8d9c1ff54857bfd059606a4c48057ec409726941` |

## Liberation Sans и Liberation Mono 2.1.5

- Правообладатели: © 2010 Google Corporation (оцифрованные данные), © 2012 Red Hat, Inc. Зарезервированные имена шрифтов (Reserved Font Names): **«Liberation»**, а также **«Arimo»**, **«Tinos»** и **«Cousine»** (исходные шрифты Google, на которых основаны Liberation Sans, Serif и Mono) — по файлу `LICENSE`. Права встраивания: `fsType = 0x0000` у всех файлов.
- Лицензия: **SIL Open Font License 1.1** — текст в [`OFL-Liberation.txt`](OFL-Liberation.txt) (файл `LICENSE` из архива без изменений).
- Источник: официальный выпуск проекта liberationfonts на GitHub, тег `2.1.5`:
  `https://github.com/liberationfonts/liberation-fonts/files/7261482/liberation-fonts-ttf-2.1.5.tar.gz`
  - SHA-256 архива: `7191c669bf38899f73a2094ed00f7b800553364f90e2637010a69c0e268f25d0`.

| Файл | SHA-256 |
|---|---|
| LiberationSans-Regular.ttf | `76d04c18ea243f426b7de1f3ad208e927008f961dc5945e5aad352d0dfde8ee8` |
| LiberationSans-Bold.ttf | `788abee4c806d660e8aee46689dd8540cd4bb98da03dcc9d171ce3efd99a9173` |
| LiberationSans-Italic.ttf | `e5bae5c4cde31f22142753855f4f8fb86da6ff39955ed3c0a11248b0d16948b0` |
| LiberationSans-BoldItalic.ttf | `698da70fc191cc5f33ad4d6d3fe830fe4624b898ea2e3169955928b7c491f1ee` |
| LiberationMono-Regular.ttf | `f2b83c763e8afd21709333370bed4774337fae82267937e2b5aea7e2fbd922c1` |
| LiberationMono-Bold.ttf | `bd62a0672d0b9b6710b01df434c80ad54fa5f0835207eb7b17b7a761463067bb` |
| LiberationMono-Italic.ttf | `605c01c711b44480a7508d349dfbf3264e81fa43d69e61cfa7d10b86e764c4d1` |
| LiberationMono-BoldItalic.ttf | `79451f3c09fe25116098853b7a2ca6e2436220ccc11af022979adbcf195be130` |

## Что разрешает OFL 1.1 и что нужно соблюдать

- Шрифты можно поставлять вместе с программой и встраивать (в том числе подмножеством) в PDF; на документы, созданные с их помощью, лицензия не распространяется.
- Шрифт нельзя продавать отдельно от программы; при поставке прикладываются уведомление о правах и текст лицензии (эти файлы).
- Если шрифт изменяется (например, исправляется ширина символа или `fsType`), изменённая версия не может называться ни одним из зарезервированных имён: «PT Astra Serif», «Liberation», «Arimo», «Tinos», «Cousine».
- В поставку (S0-09, S0-10) нужно включить тексты лицензий (`OFL-*.txt`) и этот файл, а в окне «О программе» — упоминание шрифтов и их лицензий.
