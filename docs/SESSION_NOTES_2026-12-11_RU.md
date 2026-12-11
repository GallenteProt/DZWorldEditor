# Заметки сессии 2026-12-11 (DZWorldEditor / DayZ World Craft)

Ветка: `codex/editor-live-preview` (worktree `~/.codex/worktrees/f5f2/DayZMapEditor`).
База: `origin/main` = `845f727` (подтянут fast-forward, конфликтов не было).

## Что изменено

### Сборка PBO — одна PBO карты
- `crates/dz-core/src/build.rs:373` `build_pbo(..., unpacked, ...)` — изолированный проект во
  временной папке: ссылка на `<id>` карты + `PrefixLinks`. `-project` AddonBuilder больше не равен
  рабочему диску, поэтому весь `P:\` не обходится (было: 352 МБ temp, 313 МБ ванильного `dz`).
- `crates/dz-core/src/build.rs:330` `PrefixLinks` — junction'ы префиксов модов из кэша распаковки
  на время сборки, снимаются в `Drop`. Ванильные папки рабочего диска не перекрываются
  (`link_if_free`).
- `crates/dz-core/src/build.rs:425` `build_pbo_at` — части (`world`, `data`, `navmesh`, surfaces/ce,
  дороги) бинаризуются по отдельности, распаковываются BankRev и **склеиваются в одну
  `<id>.pbo`**. `res`/`source` копируются как есть.
- `crates/dz-core/src/build.rs:530` `binarise_configs` + `cfg_convert()` (`:137`) — `config.cpp` →
  `config.bin` официальным CfgConvert для скопированных без AddonBuilder частей.
- `crates/dz-core/src/build.rs:102` `effective_work_drive()` — fallback рабочего диска в
  `%LOCALAPPDATA%\DayZWorldCraft\work-drive`, чтобы сборка шла без `P:\`.
- `crates/dz-core/src/build.rs:555` `copy_tree` — копирование дерева для склейки.
- `crates/dz-core/src/linked_assets.rs:63` `link_dir` / `:90` `unlink_dir` — junction/symlink без
  копирования данных.
- `crates/dz-core/src/build/preview.rs:230` — Play (F5) использует те же `PrefixLinks`; одна PBO
  распаковывается в loose-файлы + маленькие config-PBO для движка.
- `crates/dz-editor/src/app.rs:4162` — сборка получает `db.linked_roots()` (распакованные моды);
  `:4106` экспорт идёт в `effective_work_drive()`.
- `crates/dz-core/examples/build_pbo.rs` (новый) — сборка без окна для проверок.

### DZE: связанный слой и позиции
- `crates/dz-core/src/dayz_editor.rs:159` `from_dayz_transform` — учитывает пивот бинаризованной
  модели (`object_matrix`), поэтому импорт не сдвигается повторно по Y.
- `crates/dz-core/src/dayz_editor.rs:173` `to_dayz_transform(..., db)` — экспорт через ту же
  матрицу.
- `crates/dz-core/src/dayz_editor.rs:524` `sync_linked_layer` — обновление слоя без потери id
  неизменившихся объектов (одна операция отмены).
- `crates/dz-core/src/dayz_editor.rs:182` `export_layer_dze`, `:188` `read_placements` — для
  проверок round-trip.
- `crates/dz-editor/src/linked_dze.rs` (новый) — подключение DZE, опрос файла (750 мс),
  автообновление, перенос в WRP, отвязка.
- `crates/dz-core/src/world.rs` — `ObjectLayer::linked_dze`, связанные слои неактивны для правок.

### Окно «Выберите моды проекта»
- `crates/dz-editor/src/project_mods.rs` (новый) — каталог источников (рабочий диск, Workshop,
  локальные папки, отдельные PBO), определение провайдеров моделей по заголовку PBO, поиск по
  имени PBO и папки, группы «Требуемые PBO» / остальные, отметки сохранённых модов.
- `crates/dz-editor/src/panels.rs:3895` — модальное окно при открытии проекта, кнопка «Открыть
  проект» (её прямоугольник сохраняется в `app.ui_probe` для автотестов).
- `crates/dz-editor/src/app.rs` — `Dialog::OpenProject`, `PendingProject`, `finish_open_project`.
- `crates/dz-editor/src/panels.rs` — связанные слои в Outliner (иконка, контекстное меню
  Reload/Transfer/Unlink), скрытие их из выбора слоя.
- `assets/lang/catalog.json` — строки диалога и слоёв (de/pl/ru).

### Хуки автоскрипта (только для проверок через `DZWE_AUTO`)
- `crates/dz-editor/src/viewport.rs:6167` `buildcmd`, `:6174` `buildreport`, `:6189` `dzelink`,
  `:6192` `layerdump`, `:6201` `waituntil`, `:6215` `clickui`, `:6227` `dzeroundtrip`.

### Документация
- `docs/guide.md` — сборка одной PBO, build-папки.
- `docs/CODEX_HANDOFF_RU.md` — переписан под фактическую архитектуру.

## Как проверено

- `cargo check --workspace --locked --all-targets` — зелёный.
- `cargo test --workspace --locked -- --test-threads=2` — 743 прошли, 0 упало.
  (По умолчанию `dz-core --lib` падает `STATUS_STACK_BUFFER_OVERRUN` на
  `road_net::junction::tests::junctions_leave_no_gaps`; воспроизведено и на чистом `845f727` —
  нехватка памяти, не регрессия.)
- GUI-прогон (`DZWE_AUTO`, реальный клик по кнопке): окно модов открывается, группа «Требуемые
  PBO» сверху с отмеченным `@MetroRPLastRayAssets2Fixed`, карта открылась — 39 945 объектов.
- DZE round-trip: 40 403 объекта, модели/позиции/ориентации совпадают с исходным `mappchill.dze`
  (`-0.0` и `0.0` считаются равными).
- Сборка (`examples/build_pbo.rs`, тот же код, что в редакторе): `LastRayMap.pbo` 101.1 МБ в
  `P:\Mods\@LastRayMap\Addons`, 3103 файла, `world\lastraymap.wrp` = `OPRW` v32,
  `data\texheaders.bin` на месте, `Cannot open object` = 0. 3072 файла — текстуры тайлов
  `data/layers` самой карты (1024×`_lca`, 1024×`_lco`, 1024×`.rvmat`), 74 МБ — `navmesh.nm`.

## Что осталось проверить

1. **Play (F5) после перехода на одну PBO**: `build/preview.rs` переделан, в DayZDiag не
   запускался. Пересобрать редактор (`cargo build -p dz-editor`) и прогнать F5 на LastRayMap.
2. **Сборка из GUI финальным кодом**: прямой прогон проверен, но редактор не пересобран после
   последних правок `preview.rs`.
3. **DZE-слой в GUI**: автообновление при изменении файла на диске, перенос DZE→WRP (кнопка и
   меню) — только код.
4. **Сборка без `P:\`** целиком: fallback есть, на машине без P: не проверялся.
5. **Поиск в окне модов**: фильтр по имени PBO/папки не проверен вводом текста.
6. `cargo clippy` не запускался (компонент не установлен).

## Известные ограничения
- Binarize падает (access violation) на уже бинаризованных моделях карты — поэтому `res` не
  бинаризуется, а копируется как есть.
- `data` бинаризовать обязательно: без AddonBuilder нет `data/texheaders.bin`, и игра не читает
  слоистые текстуры тайлов.
