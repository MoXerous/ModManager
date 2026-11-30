# Task 6 — تقرير التحقق النهائي

**الفرع:** `feat/dynamic-metadata-views` · **HEAD قبل العمل:** `eac811e` · **المستودع:** `E:\ModManager`

**ملاحظة حالة ابتدائية:** كان `.superpowers/sdd/task-4-report.md` معدَّلًا قبل بدء هذه الجلسة. لم ألمسه، ولم أضفه إلى الـ commit.

---

## ما تغيّر

إصلاح واحد فقط: تجديد الأثر المولَّد `docs/spec/parity.md` عبر `node scripts/build-parity-matrix.mjs`.

الفرق الوحيد في السطر الخاص بـ `F-165`: عدد مراجع الكود انتقل من `(+8)` إلى `(+12)` — نتيجة إضافة ملفات الكود الجديدة في المهام 1-5 التي تحمل المعرّف `F-165`. هذا تجديدٌ لمخرَج مولَّد آليًّا، وليس تعديلًا المواصفة أو لمنطق بوابة التطابق.

لم تظهر فروق في الـ bindings بعد `cargo test --workspace`، فلم يوجد ما يُلتزم منها. لم تُنشأ أي ملفات `preview-mock.html` أو `src/preview-mock.tsx` مؤقتة.

---

## ما تحقّقتُ منه (الأوامر ونتائجها)

### 1. `cargo fmt --all -- --check`

```
EXIT_CODE=0
```

بلا إخراج — التنسيق متطابق.

### 2. `cargo clippy --workspace --all-targets -- -D warnings`

```
    Checking modmanager-tauri v0.1.0 (E:\ModManager\src-tauri)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 50.93s
EXIT_CODE=0
```

### 3. `cargo test --workspace`

**التوازي:** استخدمتُ الافتراضي (بدون `-j 1`)؛ لم يحدث OOM.

```
test result: ok. 633 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 15.38s   (mm_core)
test result: ok. 271 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 92.50s   (modmanager_lib)
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s      (modmanager_tauri main)
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s      (Doc-tests mm_core)
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s      (Doc-tests modmanager_lib)
EXIT_CODE=0
```

المجموع: **904 اختبار ناجح، 0 فاشل**. من ضمنها اختبارات `spec_metadata_*` و`spec_f164/f165` الخاصة بهذه المجموعة من المهام. الـ bindings لم تتغير.

### 4. `pnpm build`

```
$ tsc && vite build
vite v8.3.4 building client environment for production...
✓ 2124 modules transformed.
dist/assets/index-DhA32UXO.css   42.08 kB │ gzip:   8.70 kB
dist/assets/index-DBIppV0S.js   691.64 kB │ gzip: 190.27 kB
(!) Some chunks are larger than 500 kB after minification.  [تحذير غير قاتل]
✓ built in 5.51s
EXIT_CODE=0
```

تحذير حجم الـ chunk سابق ومعروف، لا يفشل البناء.

### 5. `node scripts/check-i18n.mjs`

```
i18n: en=859 ar=991 used=476
i18n: ok — 0 errors, 45 warnings
EXIT_CODE=0
```

التحذيرات الـ 45 من نوع `W2` (مفاتيح غير مستعملة في الكود)، وهي سابقة ولا تمنع البوابة.

### 6. بوابات التطابق والتدقيق

- `pnpm parity:check` — **فشل في المرة الأولى**: `parity: out of date — run node scripts/build-parity-matrix.mjs` (EXIT_CODE=1). بعد التجديد الموصوف أعلاه: `parity: up to date` (EXIT_CODE=0). ✅
- `pnpm feature-parity:check` — `feature-parity: up to date` (EXIT_CODE=0). ✅
- `pnpm audit:check` — `audit: findings up to date` (EXIT_CODE=0). ✅

### 7. المتصفح (فحص محدود كما طُلب)

- شغّلتُ `pnpm dev` في الخلفية؛ `http://localhost:1420/` استجاب `200` ثم سقط بعد إعادة تشغيل الخادم (`502`)، فأعدتُ تشغيله.
- محاولة أولى بأداة REA انقطعت بسبب إعادة تشغيل الخادم؛ توفرت afterward أداة المتصفح داخل التطبيق، فاستخدمتها.
- فحص واحد محدود: فتحتُ التطبيق، التقطتُ **لقطة شاشة واحدة**، وقرأتُ **سجل الـ console من نوع error مرة واحدة**.
- النتيجة: عنوان الصفحة `ModManager`، الواجهة عربية RTL، **صفر أخطاء console**، ولا مفاتيح i18n خام ظاهرة في الـ snapshot أو اللقطة. اللقطة محفوظة في:
  `C:\Users\LOQ\.cache\opencode\browser-exports\bb2552b53f522c9a34633c4a6eb438b53d841f4d468b46a8d2ec202c40a4b619\7928b52c-347a-4e25-ac11-251808b2a121\0\screenshot.jpeg`
- تظهر بطاقة "خطأ داخلي غير متوقع" لأن التطبيق فُتح في متصفح عادي بلا Tauri IPC؛ هذا متوقع outside the Tauri shell ولا يترجم إلى خطأ console.

---

## ما لم أتحقق منه

- قائمة المتصفح الكاملة (7 بنود: مؤشر جلب عند البدء · قوائم الإصدار/المحمل في Browse وNew Instance · مفتاح القيمة المخصصة · أوضاع العرض الثلاثة في Browse · أوضاع العرض الثلاثة للمحتوى المثبَّت · صفر أخطاء console · صفر مفاتيح i18n خام) — التزمتُ بالفحص المختصر المطلوب، لذا تحققتُ فقط من اللقطة، وصفر أخطاء console، وغياب مفاتيح i18n خام في الشاشة الأولى. بقية البنود التفاعلية **غير مُتحقَّق منها**.
- لم أشغّل التطبيق داخل Tauri الفعلي؛ البيئة المتاحة Were browser-only.

---

## أسئلة وقرارات مطلوبة منك

- لا شيء عاجل. يكفي أن يراجع الأب التغيير الوحيد في `docs/spec/parity.md` قبل الدمج.

---

## الخطوة التالية المقترحة

دمج الفرع `feat/dynamic-metadata-views` في الفرع الأساسي بعد مراجعة الـ commit أدناه؛ لا دمج من قبلي.

**Commit:** `chore: refresh generated spec parity matrix`

---
---

# Task 6 (الجولة الختامية) — تقرير إصلاح ملاحظات المراجعة النهائية

**الفرع:** `feat/dynamic-metadata-views` · **HEAD قبل العمل:** `2f614b5` · **الأساس:** `34dae49`
**الالتزام:** `bba3b19d678fce63510c776e46eae3119ed72d0d` — `fix: close the remaining metadata and select gaps`
**ملاحظة حالة:** `.superpowers/sdd/task-4-report.md` كان معدَّلاً في شجرة العمل عند البدء؛ تبيّن أنه التقرير الصحيح لهذا الفرع (يذكر D-001، أوضاع العرض الثلاثة، وتخطي الفحص البصري)، فالتزمتُ به كما هو. ملف `progress.md` و`task-6-report.md` مهمَLAN من Git (`gitignored`)؛ الأول حُدِّث، والثاني يُكتب فيه هذا التقرير. لم يُمسس `docs/spec/feature-parity.json` ولا `docs/spec/feature-parity.md`، ولم تُضَف أي تبعية.

## ما تغيّر

1. **`src/app/pages/NewInstanceDialog.tsx`** — `versionCustom` و`loaderCustom` يبدأآن الآن بـ `false`. الحوار يفتح بقوائم مغلقة مدعومة بالبيانات الوصفية، وخيار `Custom value…` وحده يحوّل الصف إلى حقل نص حر. القيمة الافتراضية المختارة تبقى فارغة، و`createRequest` يرسل `null` عند الفراغ (لم يتغيّر).
2. **`core/src/metadata/mod.rs`** — `parse_loaders` يصفّي الآن إلى المعرّفات الأربعة التي يستطيع التطبيق فعلاً كتابتها/استيرادها (`fabric`, `forge`, `neoforge`, `quilt`) بالترتيب نفسه، مع الاحتفاظ بشرط `supported_project_types` يحمل `"mod"`. القائمة **مصدرها Modrinth** لكنها مُقيَّدة قصداً بهذه الأربعة: نقطة النهاية الحية تُعيد نحو 24 اسماً (`paper`, `bukkit`, `waterfall`, `babric`, `rift`, `liteloader`, …) لا يعترف بها `modpack/export.rs:53-60` ولا `modpack/archive.rs:580-584`. هذا قيد هندسي مقصود داخل التطبيق، لا انحراف عن طلب المستخدم.
3. **`core/src/metadata/mod.rs`** — `refresh_metadata` لا يحفظ استجابة فارغة بعد الآن: إذا كانت `game_versions` **أو** `loaders` فارغة، يعيد `read_cached_or_fallback(db)` (مصدرها `cache` أو `fallback`) ويترك الـ cache السابق دون مساس. الاستجابة `[]` القابلة للتحليل لم تعد تُعدّ نجاحاً.
4. **`core/src/metadata/tests.rs`** — أُضيف معرّف غير مدعوم (`paper` بنوع `mod`) إلى اختبار المحمّلين مع تأكيد استبعاده وترتيب fabric → neoforge؛ وأُضيف اختبار `spec_metadata_empty_remote_tags_fall_back_without_persisting` باستخدام `wiremock` الموجود أصلاً: يستجيب `/tag/game_version` و`/tag/loader` بـ `[]`، ثم يتحقق من `source == "fallback"`، وأن القوائم المدمجة بقيت ممتلئة، وأن الـ cache لم يُكتب، ثم يُثبت أن لقطة سابقة تُعاد بـ `source == "cache"`.
5. **`src/app/pages/BrowsePage.tsx` + `src/i18n/{en,ar}.json`** — سطر خافت أسفل أدوات الإصدار/المحمل يعرض `t(\`metadata.source.${source}\`)` من `useMetadata()`، بالمفاتيح الثلاثة الجديدة في اللغتين. السطر كامل العرض بلا `text-left`، فلا تأثير له على RTL.
6. **`.superpowers/sdd/progress.md`** — جُدِّد: الأساس `34dae49`، المهام 1-6 مكتملة بسلاسل الالتزامات `1c38313 → 185b789 → 2289f39 → 9bc6a64 → 34a3600 → 237688b → eac811e → 2f614b5` موزّعة على المهام الست.

## ما تحقّقتُ منه (الأوامر ومخرجاتها المضبوطة)

### 1. `cargo test -p mm-core spec_metadata` — نجح

```
   Compiling mm-core v0.1.0 (E:\ModManager\core)
    Finished `test` profile [unoptimized + debuginfo] target(s) in 13.58s
     Running unittests src\lib.rs (target\debug\deps\mm_core-2f37af76dfe399dd.exe)

running 4 tests
test metadata::tests::spec_metadata_release_versions_only_and_sorted ... ok
test metadata::tests::spec_metadata_loaders_keep_name_and_project_types ... ok
test metadata::tests::spec_metadata_snapshot_falls_back_to_constants_when_cache_empty ... ok
test metadata::tests::spec_metadata_empty_remote_tags_fall_back_without_persisting ... ok

test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.04s

EXIT_CODE=0
```

### 2. `cargo fmt --all -- --check` — نجح

```
FMT_EXIT=0
```
(بلا إخراج؛ بعد تعديل تنسيق واحد في `tests.rs` أعاد `cargo fmt --all` الفحص إلى نظيف.)

### 3. `cargo clippy --workspace --all-targets -- -D warnings` — نجح

```
    Checking mm-core v0.1.0 (E:\ModManager\core)
    Checking modmanager-tauri v0.1.0 (E:\ModManager\src-tauri)
    Checking mm-cli v0.1.0 (E:\ModManager\cli)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 45.23s
CLIPPY_EXIT=0
```

### 4. `cargo test --workspace -j 1` — نجح (استخدمتُ `-j 1` كما طُلب لتجنّب OOM)

```
test result: ok. 634 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 17.10s
test result: ok. 271 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 87.13s
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
EXIT_CODE=0
```
المجموع 905 اختباراً ناجحاً، 0 فاشل. السجل الكامل (963 سطراً) محفوظ في:
`C:\Users\LOQ\.local\share\opencode\shell\global\sh_210c466dc001Dfo0IIhJD3MDfi.out`.
لم تتولَّد فروق في `src/bindings` (لم يتغيّر أي DTO)، فلا شيء يُلتزم من هذه الناحية.

### 5. `pnpm build` — نجح

```
$ tsc && vite build
vite v8.3.4 building client environment for production...
✓ 2124 modules transformed.
dist/assets/index-DhA32UXO.css   42.08 kB │ gzip:   8.70 kB
dist/assets/index-gMZpHp1D.js   692.28 kB │ gzip: 190.42 kB
(!) Some chunks are larger than 500 kB after minification.  [تحذير غير قاتل]
✓ built in 1.93s
EXIT_CODE=0
```
تحذير حجم الحزمة سابق ومعروف، لا يُفشل البناء.

### 6. `node scripts/check-i18n.mjs` — نجح

```
i18n: en=862 ar=994 used=476
i18n: ok — 0 errors, 45 warnings
EXIT_CODE=0
```
التحذيرات الـ45 هي `W2` القديمة نفسها (مفاتيح إنجليزية غير مستعملة)؛ لا تحذير على المفاتيح الثلاثة الجديدة لأنها تحت البادئة الديناميكية `metadata.source.`.

### 7. بوابات التطابق والتدقيق — كلها نجحت

```
$ node scripts/build-parity-matrix.mjs --check
parity: up to date
PARITY_EXIT=0
$ node scripts/build-feature-parity.mjs --check
feature-parity: up to date
FEATURE_PARITY_EXIT=0
$ node scripts/build-audit-report.mjs --check
audit: findings up to date
AUDIT_EXIT=0
```

حالة الشجرة قبل الالتزام (لا شيء من `docs/spec` مذكور فيها):

```
 M .superpowers/sdd/task-4-report.md
 M core/src/metadata/mod.rs
 M core/src/metadata/tests.rs
 M src/app/pages/BrowsePage.tsx
 M src/app/pages/NewInstanceDialog.tsx
 M src/i18n/ar.json
 M src/i18n/en.json
```

## ما لم أتحقق منه

- **الفحص البصري داخل Tauri (غير مُتحقَّق):** لم أفتح التطبيق في نافذة Tauri، ولم ألتقط لقطة، ولم أرَ سطر مصدر البيانات ولا القوائم المغلقة على الشاشة. التحقق هنا بنائي (build + i18n + منطق core). تقرير Task 4 الأصلي يذكر صراحةً تخطي الفحص البصري (D-001، البطاقات، القائمة) — حُفظ كما هو ولم أكرره.
- **السلوك الحي لـ Modrinth:** لم أستعلم نقطة نهاية الوسوم الحية؛ الاعتماد على وصف المراجعة بأنها تُعيد ~24 اسماً، وتغطية السلوك محلياً بـ wiremock.
- لم أشغّل `pnpm tauri dev`؛ لا حاجة له في بوابات التعريف.

## ملاحظات مسجَّلة من المراجعة (بلا تغيير كود)

1. **فقدان إمكانيات في بطاقات/قائمة Browse:** أزرار التحديد والمفضّلة و`:onNearEnd` (التحميل التلقائي عند نهاية التمرير) تعمل في وضع الجدول فقط؛ في البطاقات والقائمة يبقى النقر يفتح المفتش، والترقيم اليدوي «Load more» متاح في كل الأوضاع. هذا مقبول كنطاق Task 4، ويُسجَّل هنا كفجورة محتملة إن أُريد تعميمها لاحقاً.
2. **وضع العرض غير محفوظ:** `viewMode` حالة محلية `useState<ViewMode>('table')` تعود إلى الجدول عند إعادة تحميل الصفحة؛ لا IPC ولا تخزين، وهو سلوك معلوم ومقصود في هذا الفرع.
3. قيد المحمّلات الأربعة المذكور أعلاه مقصود وليس انحرافاً.

## أسئلة وقرارات مطلوبة منك

1. هل تريد مهمة تالية لتعميم التحديد/المفضّلة والتحميل التلقائي على البطاقات والقائمة؟
2. هل يُخزَّن `viewMode` في مهمة لاحقة، أم يبقى افتراضي الجدول عند كل فتح؟
3. هل يكفي التحقق البنائي الحالي، أم تريد فحصاً بصرياً قصيراً في Tauri للقوائم المغلقة وسطر المصدر؟

## الخطوة التالية المقترحة

دمج `feat/dynamic-metadata-views` بعد مراجعة هذا الالتزام؛ لا دمج من قبلي. إن رغبتَ بتعميم إمكانيات الجدول أو حفظ وضع العرض، فلتكن مهمة مستقلة تالية.
