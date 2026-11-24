# تصميم: وسوم مودرينث الديناميكية وأوضاع عرض المودات

> **الحالة:** معتمد من المستخدم 2026-11-23، بانتظار المراجعة النهائية قبل تحويله إلى خطة تنفيذ.
> **المصادر:** `AGENTS.md` §5.2 (الويبفيو لا يلمس الشبكة) · `docs/spec/features.md` · `docs/spec/screens.md` · `.opencode/analyses/audit/defects.md` D-001.
> **اللغة:** نثر عربي، والمعرّفات وأسماء الملفات بالإنجليزية.

---

## 1. المشكلة والهدف

أربعة عيوب مؤكَّدة بالكود:

| # | العيب | الدليل |
|---|---|---|
| 1 | لا جلب من Modrinth لـ`/tag/game_version` أو `/tag/loader`؛ القوائم ثابتة في `src/app/gameTarget.ts:27-41` (١٠ إصدارات + ٤ لودرات). لا يوجد prefetch عند الفتح ولا تخزين سوى جدول `api_cache` غير المستخدم (`core/src/db/schema.rs:37-41`, `core/src/db/cache.rs`). | استكشاف النواة/الواجهة |
| 2 | مربع «مثيل جديد» يستخدم حقلَي نص حر: `src/app/pages/NewInstanceDialog.tsx:201-218`. | استكشاف الواجهة |
| 3 | نتائج البحث تتراصّ رأسيًا: `src/app/browse/ResultsTable.tsx:40` يبني اسن Tailwind ديناميكيًا لا يُولَّد، و`:116`/`:193` بلا `display:grid`. موثّق بصريًا في D-001. | `defects.md:9-40` |
| 4 | لا يوجد مبدّل عرض؛ القديم كان جدولًا بـ١٣ عمودًا (`D:\latest_project\app\ui\pages\discover_results.py:11-25`). | استكشاف القديم (للقراءة فقط) |

الهدف: جلب وسوم Modrinth **مرة عند كل فتح للتطبيق**، تخزينها، وجعل كل القوائم المنسدلة تقرأ من مصدر واحد؛ تحويل حقلي الإصدار واللودر في «مثيل جديد» إلى قوائم مُغلقة مع خيار مخصص؛ إصلاح جدول النتائج؛ وإضافة أوضاع عرض (جدول/بطاقات/قائمة) على البحث **و**المحتوى المثبّت.

---

## 2. القرارات المتفق عليها

| القرار | القيمة |
|---|---|
| مكان التخزين | SQLite `api_cache` + الثوابت الحالية كبديل عند الفشل |
| توقيت التحديث | مرة عند كل فتح للتطبيق (دائمًا محاولة جلب عن بُعد) |
| ولاء البيانات | كل القوائم تقرأ من مخزن الوسوم الجديد، لا من الثوابت المبعثرة |
| «مثيل جديد» | Combobox مُغلق + خيار «قيمة مخصصة…» |
| أوضاع العرض | جدول مُصلَّح · بطاقات · قائمة، على البحث وعلى المحتوى المثبّت |
| طريقة الجلب | النواة عبر IPC فقط — لا طلبات من الويبفيو (`AGENTS.md §5.2`) |

---

## 3. البنية

### 3-1. النواة (UI-free)

| الملف | المسؤولية |
|---|---|
| `core/src/providers/mod.rs` | إضافة `list_game_versions() -> Vec<String>` و`list_loaders() -> Vec<LoaderTag>` إلى `Provider` |
| `core/src/providers/modrinth.rs` | تنفيذ: `GET /tag/game_version` مع «release فقط»، و`GET /tag/loader` مع `name` + `supported_project_types` وترتيب مُفضَّل |
| `core/src/metadata/mod.rs` (جديد) | `refresh_metadata(&Db, &Provider) -> MetadataSnapshot`؛ يكتب في `api_cache` بمفتاح `modrinth.tags.v1` و`fetched_at`؛ عند الفشل يقرأ الكاش ثم الثوابت |
| `core/src/metadata/tests.rs` (جديد) | اختبارات: تحليل الوسوم، تصفية non-release، ترتيب اللودرات، TTL/البديل |

قواعد: لا `unwrap()`/`expect()` في الإنتاج؛ أخطاء مُصنَّفة (`MetadataUnavailable`)؛ لا تبعيات جديدة (reqwest/serde موجودان).

### 3-2. IPC و DTOs

- أمر جديد `get_metadata` في `src-tauri/src/commands/` يُعيد `MetadataDto { gameVersions: Vec<String>, loaders: Vec<String>, fetchedAt: String, source: String }`.
- `source` ∈ `remote | cache | fallback` — تظهر في واجهة صغيرة («محدَّث من مودرينث» / «من التخزين المحلي»).
- ts-rs تُولّد `src/bindings/MetadataDto.ts` عبر `cargo test --workspace`؛ تُودَع في git.
- `src/lib/ipc.ts` يضيف `getMetadata()` — كل الوصول من مكان واحد (`AGENTS.md §5.2`).

### 3-3. التخزين والاستهلاك في الواجهة

- `src/app/metadata.ts` (جديد): مخزنٌ صغير بنمط `gameTarget.ts` (`useSyncExternalStore`) يُهيَّأ من الثوابت ثم يُحدَّث من `getMetadata()` عند bootstrap.
- `main.tsx`/`App.tsx`: استدعاء واحد غير حاجز (fire-and-forget مع معالجة خطأ) عند التركيب.
- `gameTarget.ts`: `GAME_VERSIONS`/`LOADERS` تصبحان قيمتين أوليتين تُستبدلان بمحتوى المخزن؛ تُحذف النسخة المكررة في `InstanceExport.tsx:20`.

### 3-4. «مثيل جديد»

- `NewInstanceDialog.tsx`: استبدال `<input>` بـ`Combobox` مُغلق (اقتراحات من المخزن) + عنصر «قيمة مخصصة…» يكشف حقل نص.
- الحقول المرسلة إلى `CreateInstanceRequest` unchanged (`minecraftVersion` · `loader`) — لا تغيير في بروتوكول IPC الحالي.

### 3-5. إصلاح D-001 وأوضاع العرض

- `ResultsTable.tsx`: استبدال `GRID` الديناميكي بـ`style={{ gridTemplateColumns: WIDTHS.map(w => `${w}px`).join(' ') }}`؛ إضافة صنف `grid` إلى صفّي الرأس `:116` والبيانات `:193`؛ التحقق بصريًا بالمتصفح المدمج.
- مكوّنات جديدة: `ResultsCards.tsx` · `ResultsList.tsx` · `ContentCards.tsx` · `ContentList.tsx` (أو مكوّنات مشتركة مُعمَّمة إن أمكن دون تعقيد).
- مبدّل `Segmented` (`table | cards | list`) في `BrowsePage.tsx` وفي `InstanceDetails.tsx` (المحتوى المثبّت) مع حفظ الاختيار في `preferences.ts`.
- مفاتيح i18n جديدة في `en.json` و`ar.json` — صفر مفاتيح خامّة، RTL سليم.

### 3-6. التحقق

- `cargo test -p mm-core metadata` · `cargo fmt --all -- --check` · `cargo clippy --workspace --all-targets -- -D warnings` · `cargo test --workspace` · `pnpm build` · `node scripts/check-i18n.mjs`.
- فحص المتصفح المدمج: القوائم المُحدَّثة · حوار المثيل الجديد · الأوضاع الثلاثة على البحث · الأوضاع الثلاثة على المحتوى المثبّت — `snapshot` + `console` + `screenshot` لكل شاشة.

---

## 4. خارج النطاق

- لا إصلاح لأي من الـ26 finding في تقرير التدقيق (شريحة منفصلة).
- لا تغيير في قرارات F-125/M4.
- لا تبعيات جديدة.
- لا تعديل على المشروع القديم `D:\latest_project`.

---

## 5. المخاطر والتخفيف

| الخطر | التخفيف |
|---|---|
| فشل الشبكة عند الفتح | كاش SQLite ثم الثوابت (`source` يُخبر المستخدم) |
| استجابة Modrinth غير متوقعة | تحقق من الشكل قبل الكتابة؛ أي خطأ ⇒ البديل |
| واجهة تمرّ `tsc` لكنها معطوبة (D-001) | فحص متصفّح إلزامي لكل وضع مع لقطة شاشة |
| حجم ملفات الواجهة | مكوّنات عرض مستقلة صغيرة بدل توسيع `ResultsTable` |

---

## 6. المراجعة الذاتية

تُجرى بعد الكتابة: فحص placeholders، التناقض، قابلية التنفيذ في خطة واحدة، والغموض؛ ويُصلَح أي عيب في المكان.
