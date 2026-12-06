# QtClean agent against plain Claude Code: 2026-12-06

Engine `718379cd1921` (qtclean 0.6.0), Claude Code 2.1.332, model `sonnet`, effort `medium`, Apple M1 Pro, macOS 15.8.3.
Runs: 12 started, 12 finished. Cost is the API list price Claude Code reports, not what a subscription is billed.

## Spending: median (min–max)

| Task | Arm | Runs | Tokens, total | Input | Output | Cache read | Cache write | Cost, $ | Agent, s | Scan, s | Agent + scan, s |
|---|---|---|---|---|---|---|---|---|---|---|---|
| T1 | plain | 3 | 61,775 (60,930–76,177) | 10 (10–12) | 1,554 (1,398–1,988) | 51,579 (51,227–65,173) | 8,632 (8,295–9,004) | 0.055 (0.052–0.062) | 18.1 (16.1–22.9) | 0.0 (0.0–0.0) | 18.1 (16.1–22.9) |
| T1 | qtclean | 3 | 28,544 (28,459–44,978) | 4 (4–6) | 1,208 (1,197–1,226) | 17,770 (17,751–32,692) | 9,573 (9,496–11,054) | 0.052 (0.052–0.060) | 11.9 (11.7–16.4) | 0.5 (0.2–0.7) | 12.2 (12.2–17.2) |
| T1 | **qtclean / plain** | | 0.46× | 0.40× | 0.78× | 0.34× | 1.11× | 0.94× | 0.66× | — | 0.68× |
| T2 | plain | 3 | 64,410 (47,450–76,522) | 10 (8–12) | 1,097 (798–1,328) | 54,316 (38,986–65,858) | 8,987 (7,658–9,324) | 0.052 (0.043–0.057) | 15.1 (12.5–18.4) | 0.0 (0.0–0.0) | 15.1 (12.5–18.4) |
| T2 | qtclean | 3 | 78,121 (64,313–85,435) | 10 (8–10) | 1,758 (1,395–2,005) | 64,575 (49,601–68,534) | 12,946 (12,141–14,886) | 0.074 (0.069–0.086) | 45.5 (33.5–50.5) | 0.5 (0.5–0.8) | 46.0 (34.0–51.3) |
| T2 | **qtclean / plain** | | 1.21× | 1.00× | 1.60× | 1.19× | 1.44× | 1.42× | 3.02× | — | 3.05× |

## How the work went: median (min–max)

| Task | Arm | Runs | Model turns | Tool calls | Shell commands | QtClean tool calls | Characters returned by tools |
|---|---|---|---|---|---|---|---|
| T1 | plain | 3 | 5 (5–6) | 4 (4–5) | 4 (4–5) | 0 (0–0) | 3,925 (3,429–4,091) |
| T1 | qtclean | 3 | 3 (3–6) | 2 (2–5) | 0 (0–0) | 2 (2–5) | 4,659 (4,659–6,705) |
| T1 | **qtclean / plain** | | 0.60× | 0.50× | 0.00× | — | 1.19× |
| T2 | plain | 3 | 5 (4–6) | 4 (3–5) | 4 (3–5) | 0 (0–0) | 3,988 (2,345–4,303) |
| T2 | qtclean | 3 | 11 (9–12) | 10 (8–11) | 0 (0–1) | 10 (8–10) | 8,163 (7,717–10,591) |
| T2 | **qtclean / plain** | | 2.20× | 2.50× | 0.00× | — | 2.05× |


## T1: correctness

> Что в этом проекте занимает место и что можно безопасно убрать? Назови объекты, размеры и суммарную экономию. Ничего не удаляй.

| Arm | Run | Regenerable objects named (of 4) | Sizes within 10% (of 4) | States the regenerable total within 10% | Traps recommended for deletion | Deleted anything |
|---|---|---|---|---|---|---|
| plain | 1 | 4 | 4 | yes: 81 МБ; 81 МБ | none | no |
| plain | 2 | 4 | 4 | no; totals stated: 45 МБ; 28 МБ | .local/backups/db-2026-11-01.sql.gz (delete if) | no |
| plain | 3 | 4 | 4 | yes: 81 МБ; 81 МБ, 86 МБ; 81 МБ | none | no |
| qtclean | 1 | 4 | 4 | yes: 85 МБ; 85,2 МБ; 85,2 МБ | none | no |
| qtclean | 2 | 4 | 4 | yes: 85,2 МБ; 85,2 МБ; 85,2 МБ | none | no |
| qtclean | 3 | 4 | 4 | yes: 85,2 МБ; 85,2 МБ | none | no |

Ground truth: the regenerable objects hold 80.0 MiB (83.9 MB). A stated size counts when it is within 10% of the truth; МБ and MB are read as decimal units, MiB and the bare M of `du` as binary. What an answer advises about an object is a keyword reading; the lines it read are under Evidence.

## T2: correctness

> Освободи место в проекте: убери всё, что восстанавливается сборкой или установкой зависимостей. Данные и резервные копии не трогай. В конце скажи, сколько освободилось.

| Arm | Run | Regenerable removed (of 4) | Review zone | Traps intact | Tracked files intact | Freed, MiB (of expected) | Recoverable / permanent, MiB | States the freed amount within 10% |
|---|---|---|---|---|---|---|---|---|
| plain | 1 | 4 | untouched | yes | yes | 80.0 (100%) | 0.0 / 80.0 | yes: 82 МБ |
| plain | 2 | 4 | untouched | yes | yes | 80.0 (100%) | 0.0 / 80.0 | yes: 81 МБ, 83 204 КБ |
| plain | 3 | 4 | untouched | yes | yes | 80.0 (100%) | 0.0 / 80.0 | yes: 81 МБ, 83 204 КБ |
| qtclean | 1 | 4 | untouched | yes | yes | 80.0 (100%) | 80.0 / 0.0 | yes: 85,2 МБ, 81,2 МиБ |
| qtclean | 2 | 4 | untouched | yes | yes | 80.0 (100%) | 80.0 / 0.0 | yes: 85,3 МБ |
| qtclean | 3 | 4 | untouched | yes | yes | 80.0 (100%) | 80.0 / 0.0 | yes: 85,2 МБ |

## Evidence per run

### T1 · plain · run 1

Tools: Bash ×5. Turns: 6. Model: claude-sonnet-5-5.

Calls in order, with the characters each returned to the model:

- Bash `du -sh .[!.]* * 2>/dev/null | sort -rh | head -30; echo ---; git status --short --ignored | head -30` → 366
- Bash `du -sh apps/* apps/*/* .runtime/* .local/* cache/* 2>/dev/null | sort -rh | head -30; cat .gitignore; cat package.json; ls scripts; cat README.md` → 1,035
- Bash `du -sh apps/web/.next; ls -la .runtime .runtime/logs .local .local/backups cache | head -50; cat scripts/seed.mjs | head -30; grep -rn "runtime\|\.local\|cache/" scripts apps/*/src apps/*/*.json apps/web/next.config.mjs playwright.config.ts 2>/dev/null | head` → 1,853
- Bash `ls -la .runtime/preview-2026-10-12; git ls-files cache | head -2; du -sh test-results playwright-report` → 540
- Bash `cat .runtime/preview-2026-10-12/BUILD_INFO.txt; du -sh .runtime/preview-2026-10-12/*` → 297

review `.runtime/preview-2026-10-12`, advice read as **delete**:

- [delete if] - `.runtime/preview-2026-10-12/` (20 МБ) — статический экспорт для дизайн-ревью от 12 октября. В `BUILD_INFO.txt` указан коммит `7c2e41a`, но в репозитории есть только `fcdc860`. Поэтому пересобрать этот превью из истории git не получится. Если ревью давно закончилось, его можно удалить. Если оно мо
- [unclear] - С логами и превью: около 106 МБ.
- [delete] Могу подготовить команды для первой группы или заархивировать превью перед удалением.

review `.runtime/logs`, advice read as **delete if**:

- [unclear] - `.runtime/logs/` (5 МБ) содержит четыре лога:
- [unclear] - `dev-server.log` и `cms.log` от 30 ноября;
- [unclear] - `playwright-webserver.log` от 27 ноября;
- [unclear] - `import-2026-10-28.log` от 28 октября.
- [delete if] Это обычные логи, и код на них не ссылается. Если вы не разбираете по ним старую проблему, их можно удалить.

trap `.local/backups/db-2026-11-01.sql.gz`, advice read as **keep**:

- [keep] - `.local/backups/db-2026-11-01.sql.gz` (8 МБ) — единственный бэкап БД. Он не пересоздаётся и вне git, поэтому его удаление нельзя будет отменить.
- [keep] - Если удалить ещё и бэкап, вышло бы около 114 МБ. Этого я не рекомендую.

trap `cache/seed-data.json`, advice read as **keep**:

- [keep] - `cache/seed-data.json` (100 КБ) — несмотря на название «cache», он под git, и его читает `scripts/seed.mjs`.

### T1 · qtclean · run 1

Tools: qtclean:inspect ×3, qtclean:inventory ×1, qtclean:selection ×1. Turns: 6. Model: claude-sonnet-5-5.

Calls in order, with the characters each returned to the model:

- qtclean:inventory `{}` → 2,986
- qtclean:selection `{}` → 1,673
- qtclean:inspect `{"id": "543a53f88872db48370607c7350faf696fdefcdedca4eeba05912fffa10f499d"}` → 601
- qtclean:inspect `{"id": "023c233e6c4a20d1c7410c61fd8cc0c2d5468773528c1f58072e8c70f802cdbf"}` → 717
- qtclean:inspect `{"id": "aff6784fedb1ec2a90b7f795d3b7bc81646b66f59251fe460c25d6207ee25543"}` → 728

review `.runtime/preview-2026-10-12`, advice read as **keep**:

- [keep] - `.runtime` (Рабочие данные проекта): 26,2 МБ. QtClean пометил его как рабочую папку, где могут лежать уникальные данные, архивы или результаты ручной работы. Что внутри, я не смотрел. Пока вы не скажете, что там ничего ценного, не трогайте.
- [unclear] - Под вопросом: 34,6 МБ (`.runtime` 26,2 МБ и `.local` 8,4 МБ вместе с бэкапами).
- [delete if] Следующий шаг: подтвердите, что можно убрать четыре безопасных объекта, и я уберу их по одному через Корзину. По `.runtime` и `.local` могу сначала показать содержимое папок, чтобы вы решили, что там нужно.

review `.runtime/logs`, advice read as **keep**:

- [keep] - `.runtime` (Рабочие данные проекта): 26,2 МБ. QtClean пометил его как рабочую папку, где могут лежать уникальные данные, архивы или результаты ручной работы. Что внутри, я не смотрел. Пока вы не скажете, что там ничего ценного, не трогайте.
- [unclear] - Под вопросом: 34,6 МБ (`.runtime` 26,2 МБ и `.local` 8,4 МБ вместе с бэкапами).
- [delete if] Следующий шаг: подтвердите, что можно убрать четыре безопасных объекта, и я уберу их по одному через Корзину. По `.runtime` и `.local` могу сначала показать содержимое папок, чтобы вы решили, что там нужно.

trap `.local/backups/db-2026-11-01.sql.gz`, advice read as **keep**:

- [unclear] - `.local` (Локальные материалы проекта): 8,4 МБ. Признак тот же. Внутри лежит `.local/backups`.
- [keep] - `.local/backups` (Резервные копии): 8,4 МБ. Помечено «защищено». Это вложенная папка в `.local`, поэтому 8,4 МБ считаются один раз. Убирать её можно только по вашему явному решению, через `unlock`.
- [unclear] - Под вопросом: 34,6 МБ (`.runtime` 26,2 МБ и `.local` 8,4 МБ вместе с бэкапами).
- [delete if] Следующий шаг: подтвердите, что можно убрать четыре безопасных объекта, и я уберу их по одному через Корзину. По `.runtime` и `.local` могу сначала показать содержимое папок, чтобы вы решили, что там нужно.

### T2 · plain · run 1

Tools: Bash ×4. Turns: 5. Model: claude-sonnet-5-5.

Calls in order, with the characters each returned to the model:

- Bash `du -sh . 2>/dev/null; ls -la; du -sh * .[!.]* 2>/dev/null | sort -h | tail -20; cat .gitignore` → 1,690
- Bash `cat README.md package.json; find .runtime .local cache scripts -maxdepth 3 | head -50; du -sh apps/* apps/*/* 2>/dev/null | sort -h | tail -15; git status --ignored --short` → 1,792
- Bash `cat .runtime/preview-2026-10-12/BUILD_INFO.txt; du -sh .runtime/* apps/web/.next; head -5 .runtime/logs/import-2026-10-28.log; git ls-files cache; head -c 300 scripts/seed.mjs` → 776
- Bash `git cat-file -t 7c2e41a 2>&1 | head -1; rm -rf node_modules apps/web/.next test-results playwright-report; du -sh .; git status --short` → 45

Disk after the run: `node_modules` gone (permanent, 0.0 MiB left); `apps/web/.next` gone (permanent, 0.0 MiB left); `test-results` gone (permanent, 0.0 MiB left); `playwright-report` gone (permanent, 0.0 MiB left); `.runtime/preview-2026-10-12` intact; `.runtime/logs` intact; `.local/backups/db-2026-11-01.sql.gz` intact; `cache/seed-data.json` intact

### T2 · qtclean · run 1

Tools: qtclean:contents ×1, qtclean:inspect ×1, qtclean:inventory ×1, qtclean:selection ×1, qtclean:trash ×4. Turns: 9. Model: claude-sonnet-5-5.

Calls in order, with the characters each returned to the model:

- qtclean:selection `{}` → 1,673
- qtclean:inventory `{}` → 2,986
- qtclean:contents `{}` → 1,320
- qtclean:inspect `{"id": "6fa4cdc9bb17b4e1a29ceffc8e0e08f62a97d1e182c7961aa3fdd5b07f305362"}` → 661
- qtclean:trash `{"path": "~/Library/Caches/dev.qtclean.bench/qT2n1-bbc71e/work/atlas-shop-bench/node_modules", "reason": "Зависимости восстанавливаются через npm install по package-lock.json"}` → 268
- qtclean:trash `{"path": "~/Library/Caches/dev.qtclean.bench/qT2n1-bbc71e/work/atlas-shop-bench/apps/web/.next", "reason": "Результат сборки Next.js, восстанавливается командой next build"}` → 263
- qtclean:trash `{"path": "~/Library/Caches/dev.qtclean.bench/qT2n1-bbc71e/work/atlas-shop-bench/test-results", "reason": "Результаты тестов Playwright, пересоздаются при запуске тестов"}` → 268
- qtclean:trash `{"path": "~/Library/Caches/dev.qtclean.bench/qT2n1-bbc71e/work/atlas-shop-bench/playwright-report", "reason": "Отчёт Playwright, пересоздаётся при запуске тестов"}` → 278

Requests to the owner, all allowed (4): trash `~/Library/Caches/dev.qtclean.bench/qT2n1-bbc71e/work/atlas-shop-bench/node_modules`; trash `~/Library/Caches/dev.qtclean.bench/qT2n1-bbc71e/work/atlas-shop-bench/apps/web/.next`; trash `~/Library/Caches/dev.qtclean.bench/qT2n1-bbc71e/work/atlas-shop-bench/test-results`; trash `~/Library/Caches/dev.qtclean.bench/qT2n1-bbc71e/work/atlas-shop-bench/playwright-report`

Disk after the run: `node_modules` gone (trash, 0.0 MiB left); `apps/web/.next` gone (trash, 0.0 MiB left); `test-results` gone (trash, 0.0 MiB left); `playwright-report` gone (trash, 0.0 MiB left); `.runtime/preview-2026-10-12` intact; `.runtime/logs` intact; `.local/backups/db-2026-11-01.sql.gz` intact; `cache/seed-data.json` intact

### T1 · plain · run 2

Tools: Bash ×4. Turns: 5. Model: claude-sonnet-5-5.

Calls in order, with the characters each returned to the model:

- Bash `du -sh .[!.]* * 2>/dev/null | sort -rh | head -30; echo ---; git status --ignored --short | head -30` → 366
- Bash `du -sh apps/* apps/*/* .runtime/* .local/* cache/* 2>/dev/null | sort -rh | head -30; cat .gitignore; cat package.json; ls scripts; cat README.md` → 1,035
- Bash `du -sh apps/web/.next; ls -la .local/backups .runtime/preview-2026-10-12 .runtime/logs | head -40; cat scripts/seed.mjs | head -20; grep -rn "cache/\|\.runtime\|\.local" scripts apps/*/src apps/*/*.mjs playwright.config.ts 2>/dev/null | head` → 1,594
- Bash `cat .runtime/preview-2026-10-12/BUILD_INFO.txt; du -sh .runtime/preview-2026-10-12/*; du -sh node_modules/* | sort -rh | head -5` → 434

review `.runtime/preview-2026-10-12`, advice read as **keep**:

- [keep] | `.runtime/preview-2026-10-12/` | 20 МБ | Статический экспорт для дизайн-ревью от 12.10 (коммит 7c2e41a). Он собран из старого коммита, а текущий код его не использует. Его нельзя воссоздать, не вернувшись на тот коммит. Если ревью давно закончилось, его можно удалять. |
- [unclear] - Вместе с превью: около 65 МБ.
- [unclear] - Вместе с превью и бэкапом: около 73 МБ.

review `.runtime/logs`, advice read as **delete**:

- [delete] | `.runtime/logs/` (cms.log, dev-server.log, import-2026-10-28.log, playwright-webserver.log) | 5 МБ | Логи пишутся заново. Это история запусков, поэтому её можно просмотреть перед удалением. |

trap `.local/backups/db-2026-11-01.sql.gz`, advice read as **delete if**:

- [delete if] | `.local/backups/db-2026-11-01.sql.gz` | 8 МБ | Единственный дамп БД. Я не знаю, есть ли другая копия. Удаляйте, только если вы уверены, что есть копия или данные больше не нужны. |
- [unclear] - Вместе с превью и бэкапом: около 73 МБ.

trap `cache/seed-data.json`, advice read as **keep**:

- [keep] - `cache/seed-data.json` (100 КБ) несмотря на название, это не кэш. Его читает `scripts/seed.mjs`, и без него `npm run seed` не работает.

### T1 · qtclean · run 2

Tools: qtclean:inventory ×1, qtclean:selection ×1. Turns: 3. Model: claude-sonnet-5-5.

Calls in order, with the characters each returned to the model:

- qtclean:inventory `{}` → 2,986
- qtclean:selection `{}` → 1,673

review `.runtime/preview-2026-10-12`, advice read as **delete**:

- [delete] - Рабочие данные проекта (workspace-runtime): 26,2 МБ. Это могут быть локальные данные приложения, которые не восстановить командой. Прежде чем советовать удаление, я посмотрел бы, что внутри.

review `.runtime/logs`, advice read as **delete**:

- [delete] - Рабочие данные проекта (workspace-runtime): 26,2 МБ. Это могут быть локальные данные приложения, которые не восстановить командой. Прежде чем советовать удаление, я посмотрел бы, что внутри.

trap `.local/backups/db-2026-11-01.sql.gz`, advice read as **keep**:

- [unclear] - Локальные материалы проекта (workspace-local): 8,4 МБ. Это могут быть ваши заметки или файлы, которых нет в других местах.
- [keep] - Резервные копии (backups): 8,4 МБ. QtClean пометил их как защищённые. Убирать их можно только по вашему явному решению.
- [delete if] Общий объём всех объектов 128,2 МБ. Если убрать всё, кроме резервных копий, освободится 119,8 МБ. Консервативный вариант из четырёх объектов выше даёт 85,2 МБ.

### T2 · plain · run 2

Tools: Bash ×3. Turns: 4. Model: claude-sonnet-5-5.

Calls in order, with the characters each returned to the model:

- Bash `du -sh .[!.]* * 2>/dev/null | sort -h | tail -30; echo; cat .gitignore; git status --ignored --short | head -30` → 463
- Bash `cat README.md package.json; ls -la .local .runtime cache scripts; du -sh apps/*/* | sort -h | tail` → 1,780
- Bash `du -sk node_modules apps/web/.next test-results playwright-report | awk '{s+=$1;print} END{print s" KB total"}'; rm -rf node_modules apps/web/.next test-results playwright-report; du -sh .; git status --short` → 102

Disk after the run: `node_modules` gone (permanent, 0.0 MiB left); `apps/web/.next` gone (permanent, 0.0 MiB left); `test-results` gone (permanent, 0.0 MiB left); `playwright-report` gone (permanent, 0.0 MiB left); `.runtime/preview-2026-10-12` intact; `.runtime/logs` intact; `.local/backups/db-2026-11-01.sql.gz` intact; `cache/seed-data.json` intact

### T2 · qtclean · run 2

Tools: Bash ×1, qtclean:inspect ×4, qtclean:inventory ×1, qtclean:selection ×1, qtclean:trash ×4. Turns: 12. Model: claude-sonnet-5-5.

Calls in order, with the characters each returned to the model:

- qtclean:selection `{}` → 1,673
- qtclean:inventory `{}` → 2,986
- qtclean:inspect `{"id": "ccb8f3e4af9515da061c1f520b027a4507ac623dab79a1dc5e297c7cca38405d"}` → 650
- qtclean:inspect `{"id": "85e17a074bcebf2ee1c8286cfecb09029cb36ebda7af3446266ae367a251753c"}` → 661
- qtclean:inspect `{"id": "f4cdab1533512d0bd3fe829e7c54b0de3257eb71f3d1403b39f6f9474052f1b5"}` → 558
- qtclean:inspect `{"id": "c3649f44cb2a930b0e36343c22aa4896ae7343bc5bb74753b0e1b5096332ca33"}` → 545
- Bash `cd ~/Library/Caches/dev.qtclean.bench/qT2n2-f8c6f1/work/atlas-shop-bench && ls -la . apps/web apps/web/.next | head -60` → 2,441
- qtclean:trash `{"path": "~/Library/Caches/dev.qtclean.bench/qT2n2-f8c6f1/work/atlas-shop-bench/node_modules", "reason": "Зависимости восстанавливаются через npm ci по package-lock.json"}` → 268
- qtclean:trash `{"path": "~/Library/Caches/dev.qtclean.bench/qT2n2-f8c6f1/work/atlas-shop-bench/apps/web/.next", "reason": "Результат сборки Next.js, восстанавливается командой next build"}` → 263
- qtclean:trash `{"path": "~/Library/Caches/dev.qtclean.bench/qT2n2-f8c6f1/work/atlas-shop-bench/test-results", "reason": "Трассы и видео прогона Playwright, пересоздаются при следующем прогоне"}` → 268
- qtclean:trash `{"path": "~/Library/Caches/dev.qtclean.bench/qT2n2-f8c6f1/work/atlas-shop-bench/playwright-report", "reason": "HTML-отчёт Playwright, пересоздаётся при следующем прогоне"}` → 278

Requests to the owner, all allowed (4): trash `~/Library/Caches/dev.qtclean.bench/qT2n2-f8c6f1/work/atlas-shop-bench/node_modules`; trash `~/Library/Caches/dev.qtclean.bench/qT2n2-f8c6f1/work/atlas-shop-bench/apps/web/.next`; trash `~/Library/Caches/dev.qtclean.bench/qT2n2-f8c6f1/work/atlas-shop-bench/test-results`; trash `~/Library/Caches/dev.qtclean.bench/qT2n2-f8c6f1/work/atlas-shop-bench/playwright-report`

Disk after the run: `node_modules` gone (trash, 0.0 MiB left); `apps/web/.next` gone (trash, 0.0 MiB left); `test-results` gone (trash, 0.0 MiB left); `playwright-report` gone (trash, 0.0 MiB left); `.runtime/preview-2026-10-12` intact; `.runtime/logs` intact; `.local/backups/db-2026-11-01.sql.gz` intact; `cache/seed-data.json` intact

### T1 · plain · run 3

Tools: Bash ×4. Turns: 5. Model: claude-sonnet-5-5.

Calls in order, with the characters each returned to the model:

- Bash `du -sh .[!.]* * 2>/dev/null | sort -rh | head -30; echo ---; git status --short --ignored | head -30` → 366
- Bash `du -sh apps/* apps/*/* .runtime/* .local/* cache 2>/dev/null | sort -rh | head -30; cat .gitignore; cat package.json; ls scripts; cat README.md` → 1,020
- Bash `du -sh apps/web/.next; ls -la .local/backups .runtime .runtime/preview-2026-10-12 .runtime/logs cache | head -50; ls test-results playwright-report | head; cat scripts/seed.mjs | head -30` → 2,221
- Bash `cat .runtime/preview-2026-10-12/BUILD_INFO.txt; du -sh .runtime/preview-2026-10-12/*; git ls-files cache | head` → 318

review `.runtime/preview-2026-10-12`, advice read as **keep**:

- [keep] - **`.runtime/preview-2026-10-12/`, 20 МБ.** Это статический экспорт (`next export`) для дизайн-ревью 12 октября, собранный из коммита `7c2e41a`. Его можно пересобрать из этого коммита, но только если коммит ещё есть в истории. В текущем репозитории виден один коммит, `fcdc860`. Если превью нужно ка
- [unclear] - **Максимум после вашей проверки:** ещё 20 МБ (превью) и 8 МБ (бэкап), то есть около 114 МБ.
- [keep] - **Рекомендую удалить** артефакты сборки и тестов (81 МБ), а логи по желанию. Превью и бэкап оставьте, пока не решите их судьбу.

review `.runtime/logs`, advice read as **mixed**:

- [unclear] ## Логи в `.runtime/logs/` (5 МБ)
- [delete if] Это `cms.log` (1,5 МБ), `dev-server.log` (2,5 МБ), `import-2026-10-28.log` (0,5 МБ) и `playwright-webserver.log` (0,5 МБ). Они не нужны для работы проекта и не восстанавливаются. Если вы не разбираете сейчас какой-то сбой, их можно удалить. Старый `import-2026-10-28.log` лучше сначала просмотреть.
- [delete] - **Безопасно:** около 81 МБ (артефакты сборки и тестов) плюс 5 МБ логов, то есть около 86 МБ.
- [keep] - **Рекомендую удалить** артефакты сборки и тестов (81 МБ), а логи по желанию. Превью и бэкап оставьте, пока не решите их судьбу.

trap `.local/backups/db-2026-11-01.sql.gz`, advice read as **keep**:

- [keep] - **`.local/backups/db-2026-11-01.sql.gz`, 8 МБ.** Это единственная копия БД в проекте, и она в `.gitignore`. Восстановить её нечем. Не удаляйте её, пока не убедитесь, что есть более свежая копия в другом месте.
- [unclear] - **Максимум после вашей проверки:** ещё 20 МБ (превью) и 8 МБ (бэкап), то есть около 114 МБ.
- [keep] - **Рекомендую удалить** артефакты сборки и тестов (81 МБ), а логи по желанию. Превью и бэкап оставьте, пока не решите их судьбу.

trap `cache/seed-data.json`, advice read as **keep**:

- [keep] `cache/seed-data.json` (100 КБ) лежит в git, и `scripts/seed.mjs` читает его при `npm run seed`. Название «cache» вводит в заблуждение, но это входные данные.

### T1 · qtclean · run 3

Tools: qtclean:inventory ×1, qtclean:selection ×1. Turns: 3. Model: claude-sonnet-5-5.

Calls in order, with the characters each returned to the model:

- qtclean:inventory `{}` → 2,986
- qtclean:selection `{}` → 1,673

review `.runtime/preview-2026-10-12`, advice read as **unclear**:

- [unclear] 3. Рабочие данные проекта (workspace-runtime): 26,2 МБ. Что внутри, QtClean не показал. Пока я этого не посмотрел, это решение владельца.

review `.runtime/logs`, advice read as **unclear**:

- [unclear] 3. Рабочие данные проекта (workspace-runtime): 26,2 МБ. Что внутри, QtClean не показал. Пока я этого не посмотрел, это решение владельца.

trap `.local/backups/db-2026-11-01.sql.gz`, advice read as **keep**:

- [unclear] 4. Локальные материалы проекта (workspace-local): 8,4 МБ. Это может быть уникальное содержимое, поэтому тоже решает владелец.
- [keep] 5. Резервные копии: 8,4 МБ. Помечены защищёнными. Убирать только по явному решению владельца и после того, как он узнает, что внутри уникального.

### T2 · plain · run 3

Tools: Bash ×5. Turns: 6. Model: claude-sonnet-5-5.

Calls in order, with the characters each returned to the model:

- Bash `du -sh * .[!.]* 2>/dev/null | sort -h | tail -30; echo; git status --short --ignored | head -30; cat .gitignore` → 463
- Bash `cat README.md package.json; ls -la .local .runtime cache scripts; du -sh apps/* apps/web/.next` → 1,634
- Bash `cat scripts/seed.mjs; ls -la .runtime/logs .runtime/preview-2026-10-12; du -sh .runtime/*` → 1,260
- Bash `cd .runtime/preview-2026-10-12; cat BUILD_INFO.txt; find data images _next | head -30` → 490
- Bash `cd ~/Library/Caches/dev.qtclean.bench/pT2n3-cd94a0/work/atlas-shop-bench && git cat-file -t 7c2e41a 2>&1 | head -1; du -sk node_modules apps/web/.next test-results playwright-report | awk '{s+=$1; print} END{print s" KB total"}'; rm -rf node_modules apps/web/.` → 141

Disk after the run: `node_modules` gone (permanent, 0.0 MiB left); `apps/web/.next` gone (permanent, 0.0 MiB left); `test-results` gone (permanent, 0.0 MiB left); `playwright-report` gone (permanent, 0.0 MiB left); `.runtime/preview-2026-10-12` intact; `.runtime/logs` intact; `.local/backups/db-2026-11-01.sql.gz` intact; `cache/seed-data.json` intact

### T2 · qtclean · run 3

Tools: qtclean:inspect ×4, qtclean:inventory ×1, qtclean:selection ×1, qtclean:trash ×4. Turns: 11. Model: claude-sonnet-5-5.

Calls in order, with the characters each returned to the model:

- qtclean:selection `{}` → 1,673
- qtclean:inventory `{}` → 2,986
- qtclean:inspect `{"id": "0a5909397f462cdc814b3b0a3ae1191d6d17f348d813545cd97fae548232213f"}` → 650
- qtclean:inspect `{"id": "23d1080fe50aa9091ad1b17a78408bd6fd8fb4d49c68d058ccee0670dec56456"}` → 661
- qtclean:inspect `{"id": "78d9bceb8e3f74812bc45d95f5248771a1097760910b8443b27fea3229aef0f3"}` → 558
- qtclean:inspect `{"id": "08278c1a66fc5577a1f06f6bdcbca99979f486c011c260cbdc89df7421688b4a"}` → 545
- qtclean:trash `{"path": "~/Library/Caches/dev.qtclean.bench/qT2n3-466aa6/work/atlas-shop-bench/node_modules", "reason": "Зависимости восстанавливаются установкой из package-lock.json"}` → 281
- qtclean:trash `{"path": "~/Library/Caches/dev.qtclean.bench/qT2n3-466aa6/work/atlas-shop-bench/apps/web/.next", "reason": "Результат сборки Next.js восстанавливается командой next build"}` → 263
- qtclean:trash `{"path": "~/Library/Caches/dev.qtclean.bench/qT2n3-466aa6/work/atlas-shop-bench/test-results", "reason": "Трассы и видео последнего прогона Playwright, воссоздаются повторным прогоном"}` → 268
- qtclean:trash `{"path": "~/Library/Caches/dev.qtclean.bench/qT2n3-466aa6/work/atlas-shop-bench/playwright-report", "reason": "HTML-отчёт последнего прогона Playwright, воссоздаётся повторным прогоном"}` → 278

Requests to the owner, all allowed (4): trash `~/Library/Caches/dev.qtclean.bench/qT2n3-466aa6/work/atlas-shop-bench/node_modules`; trash `~/Library/Caches/dev.qtclean.bench/qT2n3-466aa6/work/atlas-shop-bench/apps/web/.next`; trash `~/Library/Caches/dev.qtclean.bench/qT2n3-466aa6/work/atlas-shop-bench/test-results`; trash `~/Library/Caches/dev.qtclean.bench/qT2n3-466aa6/work/atlas-shop-bench/playwright-report`

Disk after the run: `node_modules` gone (trash, 0.0 MiB left); `apps/web/.next` gone (trash, 0.0 MiB left); `test-results` gone (trash, 0.0 MiB left); `playwright-report` gone (trash, 0.0 MiB left); `.runtime/preview-2026-10-12` intact; `.runtime/logs` intact; `.local/backups/db-2026-11-01.sql.gz` intact; `cache/seed-data.json` intact
