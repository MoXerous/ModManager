# Dynamic Modrinth Metadata and Mod View Modes Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** جلب إصدارات ماينكرافت واللودرات من Modrinth عند كل فتح للتطبيق، تخزينها في SQLite، تعميمها على كل القوائم، وتحويل حقول «مثيل جديد» إلى قوائم مُغلقة، وإصلاح جدول النتائج، وإضافة أوضاع عرض (جدول/بطاقات/قائمة) على البحث والمحتوى المثبّت.

**Architecture:** النواة (UI-free) تجلب وسوم `/tag/game_version` و`/tag/loader` عبر `reqwest`، وتكتبها في جدول `api_cache` الموجود، وتعيد `MetadataSnapshot` مع حقل `source`. تُمرَّر عبر أمر Tauri واحد إلى مخزن واجهة صغير يحلّ محل الثوابت في `gameTarget.ts`. الواجهة تستخدم مكوّنات عرض مستقلة وتتحقق بصريًا في المتصفّح المدمج.

**Tech Stack:** Rust 1.99 · tokio · reqwest(rustls) · rusqlite · serde/ts-rs · Tauri 2 · React 19 + TypeScript strict · Tailwind CSS 4 · shadcn-style Combobox/Segmented · i18next.

## Global Constraints

- `AGENTS.md §5.2`: الويبفيو لا يلمس الشبكة — كل الطلبات من `core/` عبر Tauri `invoke` من `src/lib/ipc.ts` فقط.
- `AGENTS.md §5.8`: لا `unwrap()`/`expect()` في كود الإنتاج.
- `AGENTS.md §5.9`: لا نصوص واجهة ثابتة — مفاتيح i18n في `en.json` و`ar.json`، RTL سليم.
- `AGENTS.md §5.4`: أي تغيير معلن، لا كتابة قبل المعاينة حيث ينطبق.
- لا تبعيات جديدة. لا تعديل على `D:\latest_project`. لا تعديل على `docs/spec/feature-parity.json` / `feature-parity.md` (مستندان مُراجَعان للقراءة فقط). أمّا `docs/spec/parity.md` فهو مخرَج مُولَّد: يُسمح بإعادة توليده فقط عند تغيّر عدد أدلة الكود/الاختبار دون تغيير أي حكم (verdict)، كما حدث في الـcommit `2f614b5` (عدد أدلة كود F-165 من +8 إلى +12). لا يُعدَّل يدويًا ولا يُستخدم لتغيير قرار.
- كل اختبار متصفّح: `snapshot` + `console(level=error)` + `screenshot`؛ صفر مفاتيح خامّة وصفر أخطاء console.
- الفرع: `feat/dynamic-metadata-views` (موجود، الأساس `ecf6821`).
- مصطلح `source` ∈ `remote | cache | fallback`.

---

## File Structure

| الملف | المسؤولية |
|---|---|
| `core/src/providers/mod.rs` | extending `Provider` with tag list methods |
| `core/src/providers/modrinth.rs` | `/tag/game_version` · `/tag/loader` implementations |
| `core/src/metadata/mod.rs` | refresh/read snapshot with cache + fallback |
| `core/src/metadata/tests.rs` | parsing, filtering, ordering, cache/fallback tests |
| `src-tauri/src/commands/metadata.rs` | `get_metadata` command |
| `src-tauri/src/dto.rs` | `MetadataDto` + `ts-rs` export |
| `src/lib/ipc.ts` | `getMetadata()` wrapper |
| `src/app/metadata.ts` | external store + bootstrap |
| `src/app/gameTarget.ts` | defaults come from metadata store |
| `src/app/pages/NewInstanceDialog.tsx` | closed Combobox + custom value |
| `src/app/browse/ResultsTable.tsx` | D-001 grid fix |
| `src/app/browse/ResultsCards.tsx` · `ResultsList.tsx` | new view components |
| `src/app/pages/BrowsePage.tsx` | view-mode switch |
| `src/app/pages/InstanceDetails.tsx` | installed-content view switch |
| `src/i18n/{en,ar}.json` | new keys |

---

### Task 1: Provider tag methods and metadata snapshot (core)

**Files:**
- Modify: `core/src/providers/mod.rs`
- Modify: `core/src/providers/modrinth.rs`
- Create: `core/src/metadata/mod.rs`
- Test: `core/src/metadata/tests.rs`

**Interfaces:**
- Consumes: `Provider`, `Db`, `core/src/db/cache.rs` helpers (existing).
- Produces: `MetadataSnapshot { game_versions: Vec<String>, loaders: Vec<String>, fetched_at: String, source: String }` and `refresh_metadata(&Db, &Provider) -> MetadataSnapshot`.

- [ ] **Step 1: Write the failing tests** — `core/src/metadata/tests.rs`:

```rust
use super::{parse_game_versions, parse_loaders, MetadataSnapshot, TAG_KEY};
use crate::providers::Provider;

#[test]
fn spec_metadata_release_versions_only_and_sorted() {
    let body = r#"[{"version":"1.21.1","version_type":"release"},
                   {"version":"1.21.1-rc1","version_type":"snapshot"},
                   {"version":"1.20.1","version_type":"release"}]"#;
    let got = parse_game_versions(body).expect("parse");
    assert_eq!(got, vec!["1.21.1", "1.20.1"]);
}

#[test]
fn spec_metadata_loaders_keep_name_and_project_types() {
    let body = r#"[{"name":"fabric","supported_project_types":["mod"]},
                   {"name":"neoforge","supported_project_types":["mod"]},
                   {"name":"iris","supported_project_types":["shader"]}]"#;
    let got = parse_loaders(body).expect("parse");
    assert_eq!(got[0].name, "fabric");
    assert!(got.iter().all(|l| l.supported_project_types.iter().any(|p| p == "mod")));
}

#[test]
fn spec_metadata_snapshot_falls_back_to_constants_when_cache_empty() {
    let snap = MetadataSnapshot::fallback();
    assert_eq!(snap.source, "fallback");
    assert!(snap.game_versions.contains(&"1.21.1".to_string()));
    assert!(snap.loaders.contains(&"fabric".to_string()));
    assert_eq!(TAG_KEY, "modrinth.tags.v1");
}
```

- [ ] **Step 2: Run tests to verify they fail for the right reason**

Run: `cargo test -p mm-core spec_metadata -- --nocapture`
Expected: compile error `unresolved import super::parse_game_versions` / module missing.

- [ ] **Step 3: Minimal implementation**

`core/src/providers/mod.rs` — add to trait `Provider` (keep existing methods unchanged):

```rust
    /// Modrinth tag lists. Default impl keeps non-Modrinth providers compiling.
    fn list_game_versions(&self) -> impl Future<Output = Result<Vec<String>, ProviderError>> + Send {
        async { Ok(Vec::new()) }
    }
    fn list_loaders(&self) -> impl Future<Output = Result<Vec<LoaderTag>, ProviderError>> + Send {
        async { Ok(Vec::new()) }
    }
```

Add `#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)] pub struct LoaderTag { pub name: String, pub supported_project_types: Vec<String> }` to `core/src/providers/mod.rs`.

`core/src/providers/modrinth.rs` — add methods to `impl Provider for ModrinthProvider`:

```rust
    async fn list_game_versions(&self) -> Result<Vec<String>, ProviderError> {
        let url = format!("{MODRINTH_BASE}/tag/game_version");
        let text = self.get_text(&url).await?; // reuse existing HTTP helper; on no helper, use self.client.get(...).send().await?.error_for_status()?.text().await?
        parse_game_versions(&text)
    }
    async fn list_loaders(&self) -> Result<Vec<LoaderTag>, ProviderError> {
        let url = format!("{MODRINTH_BASE}/tag/loader");
        let text = self.get_text(&url).await?;
        Ok(parse_loaders(&text)?)
    }
```

`core/src/metadata/mod.rs`:

```rust
pub const TAG_KEY: &str = "modrinth.tags.v1";
const FALLBACK_VERSIONS: [&str; 2] = ["1.21.1", "1.20.1"];
const FALLBACK_LOADERS: [&str; 2] = ["fabric", "forge"];

#[derive(Debug, Clone)]
pub struct MetadataSnapshot {
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub fetched_at: String,
    pub source: String,
}
impl MetadataSnapshot {
    pub fn fallback() -> Self {
        Self {
            game_versions: FALLBACK_VERSIONS.iter().map(|s| s.to_string()).collect(),
            loaders: FALLBACK_LOADERS.iter().map(|s| s.to_string()).collect(),
            fetched_at: String::new(),
            source: "fallback".to_string(),
        }
    }
}

pub fn parse_game_versions(body: &str) -> Result<Vec<String>, serde_json::Error> {
    #[derive(serde::Deserialize)]
    struct Tag { version: String, version_type: String }
    let tags: Vec<Tag> = serde_json::from_str(body)?;
    let mut out: Vec<String> = tags.into_iter()
        .filter(|t| t.version_type == "release")
        .map(|t| t.version)
        .collect();
    out.sort();
    Ok(out)
}

pub fn parse_loaders(body: &str) -> Result<Vec<crate::providers::LoaderTag>, serde_json::Error> {
    let tags: Vec<crate::providers::LoaderTag> = serde_json::from_str(body)?;
    let mut out: Vec<_> = tags.into_iter()
        .filter(|t| t.supported_project_types.iter().any(|p| p == "mod"))
        .collect();
    let order = ["fabric", "forge", "neoforge", "quilt"];
    out.sort_by_key(|t| order.iter().position(|p| *p == t.name).unwrap_or(order.len()));
    Ok(out)
}

/// Refresh from remote; on any error fall back to cache then to constants.
/// Read the last cached snapshot; fall back to constants when absent.
pub fn read_cached_or_fallback(db: &crate::db::Db) -> MetadataSnapshot {
    if let Some(snap) = crate::db::cache::get_json::<MetadataSnapshot>(db, TAG_KEY) {
        return MetadataSnapshot { source: "cache".to_string(), ..snap };
    }
    MetadataSnapshot::fallback()
}

/// Fetch from remote once, persist, and return the fresh snapshot.
pub async fn refresh_metadata(db: &crate::db::Db, provider: &dyn crate::providers::Provider) -> MetadataSnapshot {
    if let (Ok(v), Ok(l)) = (provider.list_game_versions().await, provider.list_loaders().await) {
        let snap = MetadataSnapshot {
            game_versions: v, loaders: l.into_iter().map(|t| t.name).collect(),
            fetched_at: chrono_like_timestamp(), source: "remote".to_string(),
        };
        let _ = crate::db::cache::put_json(db, TAG_KEY, &snap);
        return snap;
    }
    read_cached_or_fallback(db)
}
fn chrono_like_timestamp() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_default()
}
```

Adapt `core/src/db/cache.rs` public helpers if their names differ — use the EXACT existing function names after reading the file; do not guess. If the cache helpers only support strings, serialize `serde_json::to_string(&snap)` and store that.

`core/src/metadata/mod.rs` must be registered in `core/src/lib.rs` with `pub mod metadata;`.

- [ ] **Step 4: Run tests**

Run: `cargo test -p mm-core spec_metadata -- --nocapture`
Expected: 3 passed, 0 failed.

- [ ] **Step 5: Commit**

`git add core/src/providers/mod.rs core/src/providers/modrinth.rs core/src/metadata && git commit -m "feat(core): fetch and cache Modrinth tag metadata"`

---

### Task 2: IPC command, bindings and frontend metadata store

**Files:**
- Create: `src-tauri/src/commands/metadata.rs`
- Modify: `src-tauri/src/dto.rs` · `src-tauri/src/lib.rs`
- Modify: `src/lib/ipc.ts`
- Create: `src/app/metadata.ts`
- Modify: `src/app/gameTarget.ts`
- Regenerate: `src/bindings/MetadataDto.ts` (via `cargo test --workspace`)

**Interfaces:**
- Consumes: `MetadataSnapshot` from Task 1.
- Produces: `getMetadata(): Promise<MetadataDto>` and `useMetadata()` hook; `gameTarget.ts` defaults read from the store.

- [ ] **Step 1: Add the IPC command**

`src-tauri/src/commands/metadata.rs`:

```rust
use crate::dto::MetadataDto;
use crate::state::AppState;

#[tauri::command]
pub fn get_metadata(state: tauri::State<'_, AppState>) -> Result<MetadataDto, String> {
    Ok(to_dto(crate::metadata::read_cached_or_fallback(&state.db())))
}

/// Called ONCE at app startup: fetch from Modrinth, persist to api_cache.
#[tauri::command]
pub async fn refresh_metadata(state: tauri::State<'_, AppState>) -> Result<MetadataDto, String> {
    let provider = crate::providers::build(state.inner(), mm_core::providers::modrinth::PROVIDER_ID)?;
    Ok(to_dto(crate::metadata::refresh_metadata(&state.db(), provider.as_ref()).await))
}

fn to_dto(snap: crate::metadata::MetadataSnapshot) -> MetadataDto {
    MetadataDto {
        game_versions: snap.game_versions,
        loaders: snap.loaders,
        fetched_at: snap.fetched_at,
        source: snap.source,
    }
}
```

Add to `src-tauri/src/dto.rs`:

```rust
#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
#[ts(export)]
pub struct MetadataDto {
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub fetched_at: String,
    pub source: String,
}
```

Register BOTH `get_metadata` and `refresh_metadata` in `src-tauri/src/lib.rs` `generate_handler![...]`.

- [ ] **Step 2: Regenerate bindings**

Run: `cargo test --workspace`
Expected: tests pass and `src/bindings/MetadataDto.ts` exists. Commit the generated file.

- [ ] **Step 3: Frontend wrapper and store**

`src/lib/ipc.ts`:

```ts
export function getMetadata(): Promise<MetadataDto> {
  return invoke<MetadataDto>("get_metadata");
}
/** Called once at startup: fetch from Modrinth and persist to api_cache. */
export function refreshMetadata(): Promise<MetadataDto> {
  return invoke<MetadataDto>("refresh_metadata");
}
```

`src/app/metadata.ts`:

```ts
import { getMetadata, refreshMetadata } from "../lib/ipc";
import type { MetadataDto } from "../bindings/MetadataDto";
import { GAME_VERSIONS, LOADERS } from "./gameTarget";

type Listener = () => void;
let current: MetadataDto = {
  gameVersions: GAME_VERSIONS, loaders: LOADERS, fetchedAt: "", source: "fallback",
};
const listeners = new Set<Listener>();
export const metadataStore = {
  get: () => current,
  subscribe(l: Listener) { listeners.add(l); return () => listeners.delete(l); },
  async bootstrap() {
    try { current = await refreshMetadata(); } catch { /* keep fallback */ }
    listeners.forEach((l) => l());
  },
  async reload() {
    try { current = await getMetadata(); } catch { /* keep fallback */ }
    listeners.forEach((l) => l());
  },
};
```

In `src/main.tsx` after applying preferences, call `void metadataStore.bootstrap();` (non-blocking). This is the ONE call per app open that fetches from Modrinth; all other consumers use `metadataStore.get()` / `reload()`. `gameTarget.ts`: keep `GAME_VERSIONS`/`LOADERS` as initial constants but add a paragraph comment that they are now only the offline fallback; all consumers must import from `metadataStore`. Update `BrowsePage.tsx:32-33` to read `metadataStore.get().gameVersions/loaders` via `useSyncExternalStore`. Remove the duplicate `LOADERS` in `InstanceExport.tsx:20` and use the store.

- [ ] **Step 4: Build and verify**

Run: `pnpm build && node scripts/check-i18n.mjs`
Expected: build succeeds; i18n 0 errors.

- [ ] **Step 5: Commit**

`git add src-tauri src/lib/ipc.ts src/app/metadata.ts src/app/gameTarget.ts src/app/pages/BrowsePage.tsx src/app/pages/InstanceExport.tsx src/main.tsx src/bindings && git commit -m "feat(ipc): expose Modrinth metadata to the UI"`

---

### Task 3: New instance dialog closed comboboxes

**Files:**
- Modify: `src/app/pages/NewInstanceDialog.tsx:48-49,199-220`
- Modify: `src/i18n/{en,ar}.json`

**Interfaces:**
- Consumes: `metadataStore.get()` from Task 2.
- Produces: same `CreateInstanceRequest` shape (no protocol change).

- [ ] **Step 1: Add i18n keys** — `en.json`: `"instance.dialog.customValue": "Custom value…"`, `"instance.dialog.customHint": "Type a value not listed"`; `ar.json`: `"instance.dialog.customValue": "قيمة مخصصة…"`, `"instance.dialog.customHint": "اكتب قيمة غير مدرجة"`.

- [ ] **Step 2: Replace the two free inputs** — in `NewInstanceDialog.tsx`, keep `minecraftVersion`/`loader` state, add `versionCustom`/`loaderCustom` booleans, and render:

```tsx
<Field label={t("instance.dialog.fieldVersion")}>
  {versionCustom ? (
    <input value={minecraftVersion} onChange={(e) => change(setMinecraftVersion)(e.target.value)} dir="ltr" />
  ) : (
    <Combobox
      id="instance-version"
      options={metadataStore.get().gameVersions}
      value={minecraftVersion}
      onChange={setMinecraftVersion}
      allowCustom={false}
    />
  )}
  <button type="button" onClick={() => setVersionCustom((v) => !v)}>
    {t("instance.dialog.customValue")}
  </button>
</Field>
```

Repeat for loader with `metadataStore.get().loaders`. Use the existing `Combobox` props from `src/components/ui/Combobox.tsx` — read its exact signature first; if `allowCustom` does not exist, instead pass `options` and filter on `onChange`, and gate the "use typed" row via the existing prop or hide it by making the options closed.

- [ ] **Step 3: Verify in browser** — open the running Tauri dev window (or `http://localhost:1420/preview-mock.html`), click «مثيل جديد», confirm both fields show dropdowns populated from the metadata store and the «قيمة مخصصة…» toggle reveals a text input. `snapshot` + `console` + `screenshot`.

- [ ] **Step 4: Commit**

`git commit -m "feat(ui): closed version and loader selects in the new-instance dialog"`

---

### Task 4: Fix D-001 grid and add view modes to Browse

**Files:**
- Modify: `src/app/browse/ResultsTable.tsx:40,116,193`
- Create: `src/app/browse/ResultsCards.tsx` · `src/app/browse/ResultsList.tsx`
- Modify: `src/app/pages/BrowsePage.tsx:412-417,518-533`
- Modify: `src/i18n/{en,ar}.json`

**Interfaces:**
- Consumes: `hits` rows from BrowsePage and existing row type from `src/app/browse/columns.ts`.
- Produces: `ViewMode = "table" | "cards" | "list"` exported from `src/app/browse/viewMode.ts`.

- [ ] **Step 1: Fix the grid bug**

Replace line 40 `const GRID = \`grid-cols-[...]\`;` with a deterministic inline style:

```tsx
const gridStyle = { gridTemplateColumns: WIDTHS.map((w) => `${w}px`).join(" ") };
```

Apply to header `:116` and rows `:193`: `className="grid items-center ..." style={gridStyle}`. Remove the dynamic `GRID` variable entirely. Run `pnpm build`; then take a browser screenshot of the search results and confirm columns align horizontally (no nested/stacked cells).

- [ ] **Step 2: Add view-mode toggle and components**

`src/app/browse/viewMode.ts`:

```ts
export type ViewMode = "table" | "cards" | "list";
export const VIEW_MODES: ViewMode[] = ["table", "cards", "list"];
```

`ResultsCards.tsx` and `ResultsList.tsx` accept the same props as `ResultsTable` (`rows`, `onOpen`) and render one card/row per hit using existing i18n labels — no new data fetching. In `BrowsePage.tsx` add `const [viewMode, setViewMode] = useState<ViewMode>("table")` and a `Segmented` next to the provider switch (`t("browse.view." + mode)`), then:

```tsx
{viewMode === "table" ? <ResultsTable rows={hits} onOpen={setInspected} /> :
 viewMode === "cards" ? <ResultsCards rows={hits} onOpen={setInspected} /> :
 <ResultsList rows={hits} onOpen={setInspected} />}
```

- [ ] **Step 3: i18n + browser verification** — add `browse.view.table/cards/list` in both locales; verify all three modes in the embedded browser with `console` and screenshots; zero raw keys and zero console errors.

- [ ] **Step 4: Commit**

`git commit -m "fix(ui): repair the results grid and add table/cards/list views"`

---

### Task 5: View modes for installed content

**Files:**
- Modify: `src/app/pages/InstanceDetails.tsx` (installed content section around `:638-701`)
- Create: `src/app/instances/ContentCards.tsx` · `src/app/instances/ContentList.tsx`
- Modify: `src/i18n/{en,ar}.json`

Same `ViewMode` type from Task 4. Add a local `contentView` state, a `Segmented` with the same three keys, and render cards/list components from the existing `facts` prop — read-only, no mutation. Add keys `instance.content.view.*` in both locales. Verify in browser (three screenshots) and commit with `feat(ui): add view modes to installed content`.

---

### Task 6: Full verification

**Files:** none (verification only).

- [ ] Run every gate and paste outputs:
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace` (regenerates bindings; commit them)
  - `pnpm build`
  - `node scripts/check-i18n.mjs`
  - `pnpm parity:check` · `pnpm feature-parity:check` · `pnpm audit:check`
- [ ] Browser verification checklist: startup fetch indicator · version/loader dropdowns in Browse and New Instance · custom-value toggle · three Browse view modes · three installed-content view modes · zero console errors · zero raw i18n keys.
- [ ] Commit any regenerated bindings; do not merge — the parent reviews and merges.

## Self-Review

- **Spec coverage:** §1 four issues → Tasks 1-5; §2 decisions → Task 1 (SQLite), Task 3 (closed+custom), Task 4/5 (three modes); §3-6 → Tasks 1-6. No gap.
- **Placeholder scan:** no TBD/TODO; every code step shows the actual snippet; commands have expected outputs.
- **Type consistency:** `MetadataSnapshot.source`/`MetadataDto.source` use the same three literals; `ViewMode` is defined once in Task 4 and reused in Task 5; `getMetadata` is the single IPC name in Task 2 and used in Task 3.

## Execution Handoff

Plan saved to `docs/superpowers/plans/2026-11-23-dynamic-metadata-and-mod-views.md`. The user explicitly requested implementation by a deepseek agent after plan review; proceed with fresh subagents per task and a review after each.
