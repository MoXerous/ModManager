# Task 1 report — Dynamic Modrinth Metadata (core)

## الحالة

**مكتمل** (GREEN). جميع التفاصيل أدناه مُتحقَّق منها بالأوامر المذكورة.

- الفرع: `feat/dynamic-metadata-views`
- الأساس: `a43380d`
- الـ commit: `1c38313` — `feat(core): fetch and cache Modrinth tag metadata`
- الملفات: 5 ملفات، 192 insertions، 2 deletions.

## ما تغيّر

1. `core/src/providers/mod.rs`
   - أضفنا `LoaderTag { name, supported_project_types }` مع `#[serde(default)]` على الحقل الثاني (بعض tag لا يرسله، فيُستبعد بأمان).
   - أضفنا طريقتين افتراضيتين إلى trait `Provider`: `list_game_versions()` و `list_loaders()` تعيدان `Ok(Vec::new())`، حتى يبقى `CurseForgeClient` مترجماً دون تعديل.
2. `core/src/providers/modrinth.rs`
   - نفّذنا الطريقتين على `ModrinthClient` عبر المسارين `/tag/game_version` و `/tag/loader` باستخدام المعامل الخاص `self.request()` (الذي يورّث retry/timeouts/User-Agent القائمة)، مع تحويل الحالة غير `200` إلى `ProviderError::Api` وال JSON الخاطئ إلى `ProviderError::InvalidJson`.
3. `core/src/metadata/mod.rs` (جديد)
   - `TAG_KEY = "modrinth.tags.v1"`، TTL = 24 ساعة، ثوابت fallback (`1.21.1`, `1.20.1` / `fabric`, `forge`).
   - `MetadataSnapshot` مع serde (لازمة للتخزين في `api_cache`) و `fallback()`.
   - `parse_game_versions` — releases فقط، مرتبة الأحدث أولاً.
   - `parse_loaders` — loaders التي تدعم `mod` فقط، بترتيب مفضل ثابت.
   - `read_cached_or_fallback` و `refresh_metadata` باستخدام `Db::cache_get` / `Db::cache_set` الفعليين مع `serde_json`.
   - `chrono_like_timestamp()` بدون `unwrap`/`expect`.
4. `core/src/metadata/tests.rs` (جديد) — اختبارات TDD الثلاثة من الـ brief، مع تأكيد "كل الـ loaders المُعادة تدعم `mod`".
5. `core/src/lib.rs` — تسجيل `pub mod metadata;`.

## ما تحقّقتُ منه (الأوامر والنتيجة)

### 1) TDD — RED
```
cargo test -p mm-core spec_metadata -- --nocapture
```
النتيجة: فشل compile بالسبب المتوقع:
```
error[E0432]: unresolved imports `super::parse_game_versions`, `super::parse_loaders`,
              `super::MetadataSnapshot`, `super::TAG_KEY`
error: could not compile `mm-core` (lib test) due to 1 previous error; 1 warning emitted
```
(التحذير كان `unused import: crate::providers::Provider` من نسخة الـ brief الحرفية.)

### 2) TDD — GREEN
```
cargo test -p mm-core spec_metadata -- --nocapture
```
```
running 3 tests
test metadata::tests::spec_metadata_release_versions_only_and_sorted ... ok
test metadata::tests::spec_metadata_snapshot_falls_back_to_constants_when_cache_empty ... ok
test metadata::tests::spec_metadata_loaders_keep_name_and_project_types ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 630 filtered out; finished in 0.00s
```

### 3) التنسيق
```
cargo fmt --all       # لتطبيق التنسيق
cargo fmt --all -- --check
```
النتيجة: لا إخراج، exit code 0.

### 4) Clippy
```
cargo clippy --workspace --all-targets -- -D warnings
```
```
Checking mm-core v0.1.0 (E:\ModManager\core)
Checking modmanager-tauri v0.1.0 (E:\ModManager\src-tauri)
Checking mm-cli v0.1.0 (E:\ModManager\cli)
Finished `dev` profile [unoptimized + debuginfo] target(s) in 22.84s
```

### 5) كل الاختبارات
```
cargo test --workspace          # فشل بيئة فقط: OOM / paging file too small
```
السبب الظاهر في السجل:
```
error[E0786]: found invalid metadata files for crate `alloc` ...
  = note: ... The paging file is too small for this operation to complete. (os error 1455)
rustc-LLVM ERROR: out of memory
```
أعدتُ التشغيل بـ job واحد:
```
cargo test --workspace -j 1
```
```
mm_core:            test result: ok. 633 passed; 0 failed
modmanager_lib:     test result: ok. 267 passed; 0 failed
modmanager_tauri:   test result: ok. 0 passed; 0 failed
Doc-tests mm_core:          ok. 0 failed
Doc-tests modmanager_lib:   ok. 0 failed
```
لم تتغير ملفات `src/bindings` (لا DTOs جديدة): `git status` بعد الاختبارات أظهر فقط ملفات المهمة.

### 6) الواجهة
```
pnpm build
```
```
$ tsc && vite build
✓ 2118 modules transformed.
dist/assets/index-ClGHcumJ.css   41.44 kB
dist/assets/index-YaecIUOx.js   680.89 kB
✓ built in 4.74s
```
تحذير تجزئة (chunk > 500 kB) موجود سابقاً ولا يمنع البناء.

### 7) الالتزام
```
git add core/src/lib.rs core/src/providers/mod.rs core/src/providers/modrinth.rs core/src/metadata
git commit -m "feat(core): fetch and cache Modrinth tag metadata"
```
```
[feat/dynamic-metadata-views 1c38313] feat(core): fetch and cache Modrinth tag metadata
 5 files changed, 192 insertions(+), 2 deletions(-)
 create mode 100644 core/src/metadata/mod.rs
 create mode 100644 core/src/metadata/tests.rs
```
لاحظتُ أن أمر الـ add في الـ brief لم يضمن `core/src/lib.rs`، لكن تسجيل `pub mod metadata;` إلزامي، فأضفتُه مع الحفاظ على رسالة الالتزام حرفياً.

## مراجعة ذاتية

- لا تبعيات جديدة؛ لا `unwrap()`/`expect()` في كود الإنتاج؛ الأخطاء `ProviderError` / `DbError` مُعالجة دون خروج raw strings عبر IPC.
- لا تعديلات على Tauri أو الواجهة أو `docs/spec`؛ `core` لا يعتمد على Tauri.
- المسارات الحقيقية استُخدمت: `Db::cache_get(key, ttl_secs)` و `Db::cache_set(key, body)` مع `serde_json` لأنHelpers العامة (`get_json`/`put_json`) غير موجودة.
- النوع الفعلي `ModrinthClient` (لا `ModrinthProvider`)، والـ trait يستخدم `#[async_trait]` لذلك كُتبت التواقيع `async fn` لا `impl Future`.
- لا يوجد helper باسم `get_text`؛ استُخدم `self.request()` الخاص الموجود، فيورّث retry وال timeouts و `User-Agent`.
- TTL 24 ساعة اختيار تنفيذي (الـ brief لم يحدده)؛ لا إزالة صريحة للـ cache، وسلوك انتهاء الصلاحية كما في `cache_get` (حذف كسول).
- `#[allow(unused_imports)]` أُضيف فوق `use crate::providers::Provider;` في الاختبارات لأن الاستيراد كما ورد في الـ brief غير مستخدم وكان سيفشل `clippy -D warnings`؛ `rustfmt` أعاد تنسيق سطر الـ assert دون تغيير معناه.

## مخاوف / نقاط تحتاج قراراً

1. **تضارب الـ brief مع اختباره**: كتلة الكود تقول `out.sort()` (تصاعدي)، لكن الاختبار(`spec_metadata_release_versions_only_and_sorted`) يتوقع `["1.21.1", "1.20.1"]` (الأحدث أولاً). فضّلتُ الاختبار المُلزِم واستخدمتُ `out.sort_by(|a, b| b.cmp(a))`. ملاحظة: الترتيب معجمي وليس رقمياً واعياً بالإصدارات (مثلاً `1.9` سيظهر قبل `1.21`)؛ إن أُريد ترتيب صحيح حقيقي نحتاج مقارناً للإصدارات واختباراً إضافياً.
2. `refresh_metadata` و `read_cached_or_fallback` لم تُختبر مباشرة (الـ brief حدد 3 اختبارات فقط)؛ مسار الـ cache/Fallback لم يُغطَّ باختبار، وكذلك طريقتا `ModrinthClient` الجديدتان بـ wiremock. أنصح بإضافتها في مهمة لاحقة إن رُغب.
3. `cargo test --workspace` بالتوازي يفشل في هذه الآلة بسبب OOM/حجم paging file؛ `-j 1` نجح. هذه مشكلة بيئة وليست كوداً، لكنها قد تظهر في CI إن كانت الذاكرة محدودة.
4. لم يُتحقَّق من السلوك الحقيقي ضد API Modrinth المباشر (لا مفتاح/لا شبكة مطلوبة لهذه المهمة)؛ تحققتُ من المنطق عبر الاختبارات المحلية فقط.

## الخطوة التالية المقترحة

Task 2 من الخطة: ربط هذه اللقطة بواجهة/IPC مع اختبارات تحقق أن fallback/cache/remote تُعرض بشكل صحيح في RTL، بعد حسم نقطة (1) أعلاه.

---

## ملحق: إصلاحات مراجعة Task 1 (fix subagent)

### ما تغيّر

- `core/src/metadata/mod.rs`: أضفت `use std::cmp::Ordering;`، واستبدلت `out.sort_by(|a, b| b.cmp(a))` بـ `out.sort_by(|a, b| compare_versions(b, a))`. الدالة الجديدة `compare_versions` تقسم الإصدار على `.` وتقارن المقاطع كأعداد `u32` حين يقبل الطرفان التحويل إليها، وإلا كمقاطع نصية، والمقطع الإضافي يُعدّ أحدث؛ النتيجة ترتيب تنازلي (الأحدث أولاً): `1.21.1 > 1.20.1 > 1.9 > 1.8.9`. حدّثتُ الـ doc comment لتبقى صادقة ("newest first") مع سطر يشرح المقارنة الرقمية. لا `unwrap()`/`expect()` في كود الإنتاج.
- `core/src/metadata/tests.rs`: أضفت إصدار `1.9` من نوع `release` إلى الـ fixture الحالي في `spec_metadata_release_versions_only_and_sorted` وأكدتُ الترتيب الكامل `["1.21.1", "1.20.1", "1.9"]` (هذا الاختبار يفشل تحت الترتيب المعجمي القديم الذي يُنتج `["1.9", "1.21.1", "1.20.1"]`)؛ وأعدتُ ترتيب الـ fixture في `spec_metadata_loaders_keep_name_and_project_types` ليظهر `neoforge` قبل `fabric` مع الإبقاء على `got[0].name == "fabric"` (إثبات فعل لترتيب التفضيل)؛ وحذفتُ `#[allow(unused_imports)]` والاستيراد غير المستخدم `use crate::providers::Provider;`. لم أضف اختباراً رابعاً.
- لا تعديلات على الواجهة أو IPC أو `docs/spec` أو التبعيات.

### ملاحظة للمهمة 2 (بدون تغيير كود)

يجب أن تبني Task 2 مزوّد **Modrinth فقط** عند استدعاء `refresh_metadata`: التوابع الافتراضية `Provider::list_game_versions()` و `Provider::list_loaders()` في `core/src/providers/mod.rs:211-217` تُعيدان متجهات فارغة، فأي مزوّد آخر (مثل CurseForge) سينتج لقطة فارغة بدل البيانات الحقيقية.

### ما تحقّقتُ منه (الأوامر وإخراجها الحرفي)

`cargo test -p mm-core spec_metadata -- --nocapture`:

```
   Compiling mm-core v0.1.0 (E:\ModManager\core)
    Finished `test` profile [unoptimized + debuginfo] target(s) in 19.83s
     Running unittests src\lib.rs (target\debug\deps\mm_core-2f37af76dfe399dd.exe)

running 3 tests
test metadata::tests::spec_metadata_snapshot_falls_back_to_constants_when_cache_empty ... ok
test metadata::tests::spec_metadata_release_versions_only_and_sorted ... ok
test metadata::tests::spec_metadata_loaders_keep_name_and_project_types ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 630 filtered out; finished in 0.00s
```

`cargo fmt --all -- --check 2>&1; Write-Output "EXIT=$LASTEXITCODE"`:

```
EXIT=0
```

`cargo clippy --workspace --all-targets -- -D warnings 2>&1; Write-Output "EXIT=$LASTEXITCODE"`:

```
    Checking mm-core v0.1.0 (E:\ModManager\core)
    Checking modmanager-tauri v0.1.0 (E:\ModManager\src-tauri)
    Checking mm-cli v0.1.0 (E:\ModManager\cli)
    Finished `dev` profile [unoptimized + debuginfo] target(s) in 9.95s
EXIT=0
```

`cargo test --workspace -j 1`: استخدمتُ `-j 1` تحسّباً لمشكلة OOM/حجم paging file المسجّلة في التقرير الأصلي (ولم تحدث هذه المرة). ملخّص النتائج الحرفي:

```
test result: ok. 633 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 11.25s
test result: ok. 267 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 86.64s
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
EXIT=0
```

`pnpm build 2>&1; Write-Output "EXIT=$LASTEXITCODE"` (المخرجات الكاملة كما ظهرت، باستثناء حروف الألوان ANSI):

```
$ tsc && vite build
vite v8.3.4 building client environment for production...
transforming...
✓ 2118 modules transformed.
rendering chunks...
computing gzip size...
dist/index.html                                                      0.48 kB │ gzip:   0.30 kB
dist/assets/ibm-plex-mono-latin-400-normal-CvHOgSBP.woff            13.14 kB
dist/assets/ibm-plex-mono-latin-500-normal-CB9ihrfo.woff            13.15 kB
dist/assets/ibm-plex-sans-latin-ext-400-normal-RBey6euL.woff        14.36 kB
dist/assets/ibm-plex-mono-latin-400-normal-DMJ8VG8y.woff2           14.70 kB
dist/assets/ibm-plex-sans-latin-ext-500-normal-D0aIdm-b.woff        14.73 kB
dist/assets/ibm-plex-sans-latin-ext-600-normal-DIrixKbi.woff        14.77 kB
dist/assets/ibm-plex-mono-latin-500-normal-DSY6xOcd.woff2           14.88 kB
dist/assets/ibm-plex-sans-latin-ext-400-normal-C5H60-Va.woff2       15.98 kB
dist/assets/ibm-plex-sans-latin-ext-600-normal-DOrvGEcy.woff2       16.44 kB
dist/assets/ibm-plex-sans-latin-ext-500-normal-DakdToA3.woff2       16.45 kB
dist/assets/ibm-plex-sans-latin-400-normal-CYLoc0-x.woff            22.10 kB
dist/assets/ibm-plex-sans-latin-400-normal-CDDApCn2.woff2           22.58 kB
dist/assets/ibm-plex-sans-latin-600-normal-Cu4Hd6ag.woff            23.87 kB
dist/assets/ibm-plex-sans-latin-500-normal-BgVn5rGT.woff            23.91 kB
dist/assets/ibm-plex-sans-latin-500-normal-6ng42L7E.woff2           24.18 kB
dist/assets/ibm-plex-sans-latin-600-normal-CuJfVYMP.woff2           24.25 kB
dist/assets/ibm-plex-sans-arabic-arabic-400-normal-CyU-ddYS.woff2   42.84 kB
dist/assets/ibm-plex-sans-arabic-arabic-400-normal-EA1o-u_Q.woff    44.13 kB
dist/assets/ibm-plex-sans-arabic-arabic-500-normal-C4MQITzh.woff2   45.29 kB
dist/assets/ibm-plex-sans-arabic-arabic-600-normal-0pRdybE_.woff2   45.68 kB
dist/assets/ibm-plex-sans-arabic-arabic-600-normal-MJZ0liF5.woff    46.78 kB
dist/assets/ibm-plex-sans-arabic-arabic-500-normal-DPXcppbm.woff    46.92 kB
dist/assets/index-ClGHcumJ.css                                      41.44 kB │ gzip:   8.58 kB
dist/assets/index-YaecIUOx.js                                      680.89 kB │ gzip: 188.45 kB

[plugin builtin:vite-reporter]
(!) Some chunks are larger than 500 kB after minification. Consider:
- Using dynamic import() to code-split the application
- Use build.rolldownOptions.output.codeSplitting to improve chunking: https://rolldown.rs/reference/OutputOptions.codeSplitting
- Adjust chunk size limit for this warning via build.chunkSizeWarningLimit.
✓ built in 2.32s
EXIT=0
```

`git status --short` بعد الاختبارات (لا تغيير في الـ bindings المولّدة):

```
 M core/src/metadata/mod.rs
 M core/src/metadata/tests.rs
```

### ما لم أتحقق منه

- لم أختبر السلوك ضد API Modrinth المباشر؛ التحقق محلي بوحدات الاختبار فقط.
- لم أشغّل `cargo test --workspace` بالتوازي (استخدمتُ `-j 1` وقايةً من OOM المعروف في هذه الآلة).

### أسئلة وقرارات مطلوبة منك

- لا أسئلة جديدة؛ ملاحظة Task 2 أعلاه مطلوب إيصالها فقط.

### الالتزام

```
fix(core): order Minecraft versions numerically newest first
```
