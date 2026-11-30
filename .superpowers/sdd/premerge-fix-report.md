# تقرير إصلاح ملاحظات المراجعة النهائية (pre-merge)

**الفرع:** `feat/dynamic-metadata-views` · **الأساس:** `bba3b19`
**الرسالة المطلوبة:** `fix: resolve pre-merge review findings`

## ما تغيّر

### أ. حرج — قفل SQLite أثناء الشبكة

- `core/src/metadata/mod.rs`: فُصل seams إلى
  `fetch_metadata(&dyn Provider) -> Option<MetadataSnapshot>` (جلب الطلبين،
  تحقّق من عدم خوّل القوائم، `source="remote"` + `fetched_at` محلّي) و
  `persist_metadata(&Db, &MetadataSnapshot)` (تسلسل + `cache_set`). وبقي
  `refresh_metadata(db, provider)` غلافًا يستدعي الاثنين ثم
  `read_cached_or_fallback` عند الفشل، فتُحفظ التوافقية مع الاختبارات القديمة.
- `src-tauri/src/commands/metadata.rs`: أُزيل `refresh_metadata_with` والـ`block_on`
  داخل `spawn_blocking`. الأمر الآن يجلب عبر `fetch_metadata` **بدون أي قفل DB**،
  ثم يأخذ `state.with_db(...)` للقراءة/الكتابة القصيرة فقط. الجسر القابل للاختبار
  `refresh_with_provider(&AppState, Box<dyn Provider>)` يحمل نفس الشكل.
- أُعيد كتابة اختبارات wiremock في الملف نفسه: النجاح ⇒ `remote` + حفظ،
  قوائم فارغة ⇒ الكاش القديم باقٍ حرفيًا، كاش تالف + فشل الشبكة ⇒ `fallback`.
  أُضيف اختبار نواة `spec_metadata_fetch_and_persist_seams_work_apart` يثبت أن
  الجلب لا يكتب شيئًا قبل `persist_metadata`.
- `src-tauri/src/state.rs`: حُذف `db_handle()` الذي لم يبقَ له مستهلك بعد إزالة
  المعالج القديم (كان سبب تحذير dead_code مع `-D warnings`).
- `src-tauri/src/dto.rs`: صُحّح التعليق — `fetched_at` مُولَّد محليًا وليس طابع
  المزوّد الزمني. جُدّد `src/bindings/MetadataDto.ts` تبعًا لـ`cargo test --workspace`
  والتزمنا بالملف المولَّد.

### ب. مهم — قيمة مخصّصة غير قابلة للوصول/تُكتب فوقها

- `src/app/pages/NewInstanceDialog.tsx`: عنصر أوّل **معطَّل** بقيمة
  `__placeholder__` يحمل `instance.dialog.selectPlaceholder`، وخيار حقيقي
  منفصل `__custom__` يحمل `customValue`. القائمات تُضبط بـ
  `value={custom ? '__custom__' : (value || '__placeholder__')}`.
- `__custom__` يكشف حقل النص، `__placeholder__` يُفرغ القيمة، وأي رمز آخر
  يختار عنصر القائمة. النص المكتوب في `versionCustomText` / `loaderCustomText`
  منفصل عن رمز القائمة، فلا يُمحى عند اختيار عنصر آخر.
- `createRequest()` يرسل النص المخصّص في الوضع المخصّص، والرمز المختار غير ذلك.
- أُضيف `instance.dialog.selectPlaceholder` و`instance.dialog.customHint` في
  `en.json` و`ar.json`؛ الثاني ظهر كـ`title` **وكـ**`aria-description` على حقلَي
  النص المخصّصين (عملي، فاكتفى المفتاحان بالKey ولم يُكتفَ بإضافتهما فقط).

### ج. مهم — الإفصاح/الخطة/سلسلة الأدلة

- `docs/superpowers/specs/2026-11-23-metadata-and-mod-views-design.md`: أُضيف قسم
  «القيود المعروفة (Known limitations)» بالعربية يذكر إصلاح قفل DB بالفصل،
  وغياب اختبار حيّ ضد Modrinth، وغياب التحديد/المفضّلة/التحميل التلقائي في
  بطاقات وقائمة Browse، وكون وضع العرض محليًا قرارًا صريحًا، وفحصًا بصريًا
  محدودًا، وتصفية اللودرات إلى أربعة معرّفات مدعومة، والأثر المؤجَّل للكاش التالف.
  عُدِّل سطر §3-5 من «حفظ الاختيار في `preferences.ts`» إلى قرار «محلي فقط».
- `docs/superpowers/plans/2026-11-23-dynamic-metadata-and-mod-views.md`: صريح الآن
  بأن `parity.md` مخرَج مُولَّد ويُسمح بإعادة توليده فقط عند تغيّر عدد الأدلة
  دون تغيير أي حكم، مع الإشارة إلى سابقة `2f614b5` (+8→+12 لـF-165). لم يُمسّ
  `feature-parity.json` ولا `feature-parity.md` (قراءة فقط).
- `docs/spec/parity.md`: أُعيد توليده بعد حذف تعليق «F-165-style»؛ التغيير الوحيد
  هو عدد أدلة كود F-165 من `(+12)` إلى `(+11)`، بلا أي تغيير حكم أو قرار.
- `.superpowers/sdd/task-3-report.md`: كُتب من جديد ليصف Task 3 **لهذا الفرع**
  (`9bc6a64` + `34a3600`، القوائم المُغلقة والبديل المحلي)، مع توثيق العيب الذي
  أُصلح هنا. حُذفت تقارير الفرع القديم `task-7/8/9-report.md`، واستُخدم `git add -f`
  لـ`task-1..6-report.md` و`progress.md`، وتحقّق أن بينها لا يوجد أي أثر لمحتوى
  WS1/WS2 القديم (`rg` نظيف).
- `.github/workflows/ci.yml`: أُضيفت خطوة `pnpm audit:test` بجوار `audit:check`.
- `.gitignore`: حُذف السطر الفارغ الزائد في نهاية الملف.

### د. ثانوي

- حُذف تعليق `F-165-style` من `src/app/instances/ContentCards.tsx` (كان يضخّم
  عدد أدلة التتبّع).
- لا يوجد معالج `cache_delete` في `core/src/db/cache.rs`، لذا **لم** تُمسَح صفوف
  `api_cache` التالفة فورًا؛ سُجّل ذلك كأثر مؤجَّل (Minor carried forward) في قسم
  القيود المعروفة. لم تُضَف أي تبعية، ولا `unwrap()`/`expect()` في الإنتاج.

## ما تحقّقتُ منه (الأوامر ونتيجتها المباشرة)

```
cargo test -p mm-core spec_metadata
   running 5 tests ... test result: ok. 5 passed; 0 failed; 0 ignored;
   0 measured; 630 filtered out; finished in 1.06s

cargo test -p modmanager-tauri spec_metadata      (فحص إضافي للجسر)
   running 5 tests ... test result: ok. 5 passed; 0 failed; 0 ignored;
   0 measured; 268 filtered out; finished in 4.91s

cargo fmt --all -- --check
   (بلا إخراج; exit=0)

cargo clippy --workspace --all-targets -- -D warnings
   Finished `dev` profile ... (exit=0)

cargo test --workspace -j 1
   mm-cli unittests: 3 passed; 0 failed
   mm-cli e2e:        8 passed; 0 failed
   mm-core unittests: 635 passed; 0 failed
   modmanager_lib:    273 passed; 0 failed
   modmanager_tauri (main): 0 tests; doc-tests mm_core/modmanager_lib: 0 tests
   (كل النتائج `ok`, exit=0; أعادت توليد src/bindings)

pnpm build
   ✓ 2124 modules transformed. ✓ built in 1.42s (exit=0)

node scripts/check-i18n.mjs
   i18n: en=864 ar=996 used=478
   i18n: ok — 0 errors, 45 warnings

pnpm parity:check
   parity: up to date (exit=0)

pnpm feature-parity:check
   feature-parity: up to date (exit=0)

pnpm audit:check
   audit: findings up to date (exit=0)

pnpm audit:test                                   (فحص إضافي للخطوة الجديدة في CI)
   audit-report tests: 7 passed (exit=0)

git diff --check
   (بلا إخراج; exit=0)
git diff --cached --check
   (بلا إخراج; exit=0 بعد إزالة سطر فارغ من task-2-report.md)
node -e "... rg WS1|WS2|audit-full-parity ..." على task-1..6/progress
   CLEAN: no audit-branch WS1/WS2 content in the kept reports
```

**ملاحظة بيئية:** محرك `E:` كان ممتلئًا تمامًا (0 بايت)، ففشلت اختبارات SQLite
وكتابة فهرس git في البداية. استُخدم `CARGO_TARGET_DIR=F:\agent-temp\opencode\mm-target`
و`TEMP/TMP=F:\agent-temp\opencode\tmp`، ونُقلت أرشيفات البناء القديمة
`E:\ModManager\target\debug` إلى `F:\agent-temp\opencode\mm-target-stale\debug`
بدون حذفها. جرّبنا مؤقتًا وصلة junction لـ`target/test-tmp` فرفضت الاختبارات
الكتابة عبرها (حماية F-038)، فأُعيدت مجلدًا حقيقيًا على `E:` قبل تشغيل البوابة
النهائية. لا يوجد أي من هذا ضمن التغييرات المُودَعة في git.

## ما لم أتحقق منه

- لا اختبار ضد استجابة Modrinth حيّة؛ كل ما سبق wiremock/loopback.
- لا فحص بصري مستقل جديد للواجهة بعد هذا الإصلاح؛ `pnpm build` يثبت الأنواع
  فقط، ومستوى الفحص البصري موثّق في «القيود المعروفة».
- لم يُقَس زمن استجابة DB تحت حمل حقيقي؛ إزالة الحظر مثبتة بالبنية والاختبارات،
  لا بقياس ١٨٠–٢٠٠ ثانية قبل/بعد.
- `pnpm audit:test` أُضيف إلى CI ولم يكن في قائمة التحقق المطلوبة، لكنه شُغّل
  محليًا ونجح (7 passed).

## أسئلة وقرارات مطلوبة منك

- إعادة توليد `parity.md` غيّرت عدد أدلة F-165 إلى `(+11)` بسبب حذف التعليق؛
  الحكم (`مُختبَر بمعرّف المواصفة`) لم يتغيّر. هذا داخل القاعدة المُعدَّلة في
  الخطة، لكن أشرتُ إليه صراحةً لأنه الرقم الوحيد الذي اختلف عن سابقة `2f614b5`.
- الأثر المؤجَّل لكاش `api_cache` التالف يحتاج قرارًا منفصلًا إن أردت معالج
  `cache_delete`؛ لم أضفه لأن التعليمات قالت «إن لم يوجد، دوّنه كأثر مؤجَّل».

## الخطوة التالية المقترحة

دمج الفرع بالرسالة المطلوبة، ثم جلسة فحص بصري مخصّصة لحوار «مثيل جديد» (خيار
«قيمة مخصصة…» في RTL) ولوضعي cards/list في Browse، وفتح بطاقة منفصلة للاختبار
الحيّ ضد Modrinth ولمعالج حذف الكاش التالف.
