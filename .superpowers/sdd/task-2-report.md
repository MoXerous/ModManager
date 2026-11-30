# Task 2 — تقرير: IPC الخاص ببيانات Modrinth الوصفية

**الفرع:** `feat/dynamic-metadata-views` · **الأساس:** `185b789` · **الـcommit:** `2289f39`
**الرسالة:** `feat(ipc): expose Modrinth metadata to the UI`

## الحالة

**مكتمل.** نُفِّذت خطوات الـbrief الخمس، مع تكييفات ضرورية ذُكرت أدناه، وكل بوابات التحقق نجحت.

## ما تغيّر

### Rust / IPC

- **`src-tauri/src/commands/metadata.rs` (جديد):**
  - `get_metadata`: يقرأ اللقطة المخزّنة أو الثوابت عبر `mm_core::metadata::read_cached_or_fallback`، دون أي طلب شبكي.
  - `refresh_metadata`: يستدعي بالضبط `crate::providers::build(state.inner(), mm_core::providers::modrinth::PROVIDER_ID)?` — مزوّد Modrinth فقط، لأن طرق الوسم الافتراضية عند بقية المزوّدين تُعيد قوائم فارغة.
  - `refresh_metadata_with(db_handle, provider)`: يمرّر `&Db` إلى `mm_core::metadata::refresh_metadata` داخل `spawn_blocking` واحدة، ويقود الـfuture بـ`tauri::async_runtime::handle().block_on(...)`؛ لا قفل `Db` ولا عمل حظر على عامل async. الأخطاء من النوع المُقيَّد `IpcError`.
  - `to_dto` يحوّل `MetadataSnapshot` إلى `MetadataDto` بلا فقدان حقول.
  - ثلاثة اختبارات جديدة بأسماء `spec_metadata_*`: شكل camelCase على السلك، قراءة الكاش، وجلب واحد + تثبيت في `api_cache` مقابل wiremock (لا شبكة حقيقية).
- **`src-tauri/src/dto.rs`:** `MetadataDto` مع `#[ts(export)]` و`#[serde(rename_all = "camelCase")]` (اتفاق باقي الـDTOs، ويطابق ما تقرأه الواجهة).
- **`src-tauri/src/state.rs`:** أُضيف `db_handle()` داخلي (`pub(crate)`) لإعطاء `Arc<Mutex<Db>>` للأمر الذي يحتاج تمرير `&Db` إلى core. لا يوجد `db()` عام؛ القفل لا يعبر `await`.
- **`src-tauri/src/commands.rs` / `src-tauri/src/lib.rs`:** إعلان الوحدة وتسجيل كلا الأمرين في `generate_handler!`.

### الواجهة

- **`src/lib/ipc.ts`:** `getMetadata()` و`refreshMetadata()` كـ wrappers وحيدين لـ`invoke` (§5.2).
- **`src/app/metadata.ts` (جديد):** مخزن خارجي (`get` / `subscribe` / `bootstrap` / `reload`) مع `useMetadata()` عبر `useSyncExternalStore`؛ القيم الابتدائية نسخ من `GAME_VERSIONS`/`LOADERS`، والفشل يُبقي آخر لقطة صالحة.
- **`src/main.tsx`:** `void metadataStore.bootstrap();` مرة واحدة بعد تطبيق التفضيلات، غير حاجز.
- **`src/app/gameTarget.ts`:** تعليق يوضّح أن الثوابت صارت بديلًا دون اتصال فقط، وكل مستهلك يقرأ من المخزن.
- **`src/app/pages/BrowsePage.tsx`:** استبدال الثوابت بـ`useMetadata()` لقوائم الإصدار واللودر.
- **`src/app/pages/InstanceExport.tsx`:** حذف `LOADERS` المكرّر؛ القائمة من `useMetadata()` و`normalizeLoader` يقرأ `metadataStore.get()`.
- **`src/bindings/MetadataDto.ts`:** وُلّد تلقائيًا بـ`cargo test --workspace`، بحقول `gameVersions` / `fetchedAt`، وهو ضمن الـcommit.

## ما تحقّقتُ منه (الأوامر ونتيجتها)

| الأمر | النتيجة |
|---|---|
| `cargo test -p modmanager-tauri spec_metadata -- --nocapture` | 3/3 نجحت |
| `cargo test --workspace -j 1` | 633 + 271 + 8 + 3 نجحت، 0 فشل (شغّلت مرتين: قبل وبعد التنسيق) |
| `cargo fmt --all -- --check` | نظيف (بعد تطبيق `cargo fmt --all`) |
| `cargo clippy --workspace --all-targets -- -D warnings` | نظيف، بلا تحذيرات |
| `pnpm build` | نجح (tsc + vite؛ تحذير حجم الـchunk موجود سابقًا) |
| `node scripts/check-i18n.mjs` | `0 errors`، 45 تحذير W2 سابقة (لم يُضَف مفتاح جديد) |
| `git status --short` بعد الـcommit | نظيف، باستثناء `.superpowers/` غير المتعقَّبة |

## ما لم أتحقق منه

- **غير مُتحقَّق:** التشغيل داخل نافذة Tauri حقيقية (`pnpm tauri dev`)؛ لا يوجد في هذه البيئة تأكيد أن `refresh_metadata` يُستدعى فعليًا عند فتح التطبيق ولا أن القوائم تُحدَّث بصريًا بعد عودة الـfetch. التحقق كان على مستوى IPC/الاختبارات والبناء فقط.
- **غير مُتحقَّق:** سلوك الشبكة الحقيقي ضد Modrinth؛ اختبارات الـwiremock تغطي الشكل والمسارات فقط.
- لم أعدّل ملفات `docs/spec/` أو ملفات parity، ولم أضف اعتمادية، ولم ألمس المشروع القديم.

## أسئلة وقرارات مطلوبة منك

1. **انحرافات عن كتل الـbrief (تحتاج إقرار المراجع):** كود الـbrief كان تخطيطيًا ولا يُترجم: `crate::metadata` الصحيح `mm_core::metadata`، و`state.db()` غير موجود في `AppState`، و`Result<_, String>` يخالف §5.3. استخدمتُ `IpcError` المُقيَّد، و`with_db` للقراءة، و`db_handle()` + `spawn_blocking` للتحديث، وأضفت `#[serde(rename_all = "camelCase")]` حتى يطابق الـDTO ما تقرأه الواجهة. وأضفتُ `useMetadata()` لأن قسم `Interfaces` يطلبه.
2. **قفل SQLite أثناء الشبكة:** دالة core `refresh_metadata(&Db, &Provider)` تأخذ `&Db` قبل الـ`await`، فيُحفظ قفل `Db` أثناء طلبَي HTTP. لا توجد مشكلة في الاختبارات، لكنها قد تؤخّر أوامر أخرى عند بدء بطيء. إن أُريد تفادي ذلك يلزم تعديل توقيع دالة core لفصل الجلب عن الكتابة (خارج نطاق هذه المهمة).
3. **تفاوت الثوابت عند التعافي:** ثوابت core عند تعذّر الشبكة هما `(1.21.1, 1.20.1)` و`(fabric, forge)` فقط، بينما ثوابت `gameTarget.ts` عشرة إصدارات وأربعة لودرات. عند أول تشغيل دون اتصال تُستبدل القائمة الأطول بالأقصر. هل نبقي سلوك الـbrief كما هو، أم ندمج القائمتين في المخزن عند `source === "fallback"`؟

## الخطوة التالية المقترحة

Task 3: تحويل حقول «مثيل جديد» إلى قوائم مُغلقة تقرأ من `metadataStore`، مع مفتاحَي i18n في `en.json` و`ar.json`، ثم تحقق بصري في المتصفّح المدمج (`snapshot` + `console` + `screenshot`). يُستحسن حسم السؤال 3 قبل Task 3 لأنه يؤثر على ما سيظهر في القوائم دون اتصال.

---

## تذييل: إصلاح مراجعة Task 2 (حارس `fallback`)

**الرسالة:** `fix(ui): keep rich local defaults when metadata refresh fails`

### ما تغيّر

- **`src/app/metadata.ts` فقط (واجهة أمامية، لا لمس لـcore/Rust/docs):**
  - `bootstrap()`: لم يَعُد يُثبّت لقطة `refreshMetadata()` قبل التحقق؛ صار يحفظها في `next` ويستدعي `commit(next)` فقط إن كان `next.source !== 'fallback'`.
  - `reload()`: الحارس نفسه على نتيجة `getMetadata()` — لقطة `cache` تُثبَّت كالمعتاد، و`fallback` تُتجاهل فقط.
  - السبب: لقطة core الاحتياطية تحمل إصدارين فقط هما `(1.21.1, 1.20.1)` ولودرين `(fabric, forge)`، فكانت تُحل محل قوائم الواجهة الابتدائية الغنية (10 إصدارات / 4 لودرات). الآن تبقى الافتراضيات المحلية عند التعافي.
  - بقيت السلوكيات الأخرى كما هي: `bootstrap()` يستدعي `refreshMetadata()` مرة واحدة، `reload()` يستدعي `getMetadata()`، والمستمعون (`listeners`) يُستدعون عبر `commit()` كما كانوا. لم أضف `listeners.forEach(...)` لأن `commit()` يُشعلهم أصلًا وإضافته تُطلقهم مرتين.

### ما تحقّقتُ منه (الأوامر ونتيجتها)

| الأمر | النتيجة (مخرجات حرفية) |
|---|---|
| `pnpm build` | `✓ 2119 modules transformed.` … `✓ built in 2.74s` — نجح (مع تحذير حجم الـchunk السابق). |
| `node scripts/check-i18n.mjs` | `i18n: en=850 ar=982 used=470` … `i18n: ok — 0 errors, 45 warnings` — 0 أخطاء. |
| `cargo fmt --all -- --check` | `(no output)` — نظيف، كما هو متوقع (لا تغيير Rust). |
| Node one-liner | `bootstrap guard: true` / `reload guard: true` — كلا الموضعين يحويان `source !== 'fallback'`. |

الأمر الرابع المستخدم:
```
node -e 'const fs=require("fs"),s=fs.readFileSync("src/app/metadata.ts","utf8");const g="source !== "+String.fromCharCode(39)+"fallback"+String.fromCharCode(39);for(const k of ["bootstrap","reload"]){const seg=s.slice(s.indexOf(k));console.log(k+" guard:",seg.includes(g));}'
```

### ما لم أتحقق منه

- **غير مُتحقَّق:** السلوك البصري داخل نافذة Tauri حقيقية؛ التحقق كان على مستوى البناء والـchecks فقط.

### ملاحظة للسجل (بلا تغيير كود)

- المراجع أشار إلى أن قفل `Db` يُحفظ أثناء طلبَي الشبكة في `refresh_metadata` (~90 ثانية أسوأ حالة، بدون deadlock). لأنّه **Minor** ولأنه خارج نطاق هذه المهمة، يُترك للتقرير النهائي ولم يُصلَح هنا (السؤال 2 أعلاه يوثّقه).

### أسئلة وقرارات مطلوبة منك

- لا شيء جديد؛ السؤال 3 في التقرير الأصلي صار محسومًا عمليًا بهذا الإصلاح (الافتراضيات الغنية تُحفظ عند `fallback`).
