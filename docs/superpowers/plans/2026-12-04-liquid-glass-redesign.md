# Kripton Liquid Glass Redesign Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Rebuild the notch UI as Apple-style "Liquid Glass" with a real Windows backdrop blur behind the notch silhouette, matching the approved mockup.

**Architecture:** A new pure-Rust geometry module computes the notch silhouette (one formula shared with Slint). A new `backdrop` module turns on DWM acrylic blur for the window and clips it to that silhouette with a window region that follows the spring every frame. Slint gets a `native-blur` flag that picks a light glass fill (blur on) or a dense tint (fallback), plus a new set of glass primitives (chip, primary, lens, well) that every view is rebuilt from.

**Tech Stack:** Rust 2021, Slint 1.18.1 (femtovg, winit), `windows` 0.62 crate (Win32 GDI/DWM/WindowsAndMessaging).

**Spec:** Approved mockup canvas — https://claude.ai/artifact/Fh34aptqLSj3J4ip2nTgra (artboards "Expanded notch — 5 pages" and "Stealth, compact & HUD states"). User decision 2026-12-04: material = **real blur** (`native-blur`), accents on.

## Global Constraints

- Visual sizes unchanged: stealth `128×4`, compact `260×28` (hover `276×30`), expanded `476×172`, headphone HUD `268×54`, charging HUD `256×50` (see `DIMENSIONS.md`). Hit-test margins unchanged.
- Font: `Segoe UI Variable Display`; numerals that tick use tabular figures where Slint allows (otherwise fixed-width boxes).
- Ink: primary `#FFFFFF`, secondary `#FFFFFF9E` (≈ .62), disabled `#FFFFFF59`.
- Glass fill, blur on: top `#26263057` → bottom `#0C0C1080`. Blur off (fallback): top `#222228E0` → bottom `#0C0C0FEB`.
- Rim light: bottom edge `#FFFFFF42`, side edges `#FFFFFF1F`; specular bloom top-left `#FFFFFF1A` fading to 0 by 60%.
- Chip: fill `#FFFFFF17`, hover `#FFFFFF2B`, border 1px `#FFFFFF38`, 1px top highlight `#FFFFFF4D`.
- Primary: fill `#FFFFFFF2`, ink `#121216`, glow `#FFFFFF2E` blur 18px.
- Lens (selected tab/segment): fill `#FFFFFF33`, border `#FFFFFF61`, top highlight `#FFFFFF8C`.
- Well (tracks, segmented bg, input): fill `#00000038`, border `#FFFFFF1A`.
- Accents: music = album dominant colour (fallback `#FF8A6B`), focus `#A29BFF`, water `#7FDCFF`→`#1F8FE0`, to-do `#FFD84D`, charging `#4ADE80`. Everything else monochrome.
- Radii: expanded bottom 30, ear 16; compact bottom 15; album art 16; chips = height/2.
- Motion curves stay as defined in `ui/theme.slint` (standard / spring / exit) and `Motion` durations.
- Blur must degrade, never break: if acrylic is unavailable, transparency effects are off, or `KRIPTON_BACKDROP=off`, the app runs with the dense tint and looks like the mockup's `tinted-no-blur`.

## Review Focus

1. **DPI scaling (125/150/175%)** — the window region must be in physical pixels; at 150% the blur must line up with the drawn silhouette, no blurred sliver outside the edge.
2. **Mid-flight reversal** — hovering in and out quickly while the spring runs must not leave a stale region (blur cut off, or blur where the notch no longer is).
3. **Transparency effects off / Windows 10 / no acrylic** — must fall back to the tint automatically with readable text.
4. **Bright or busy wallpaper behind the notch** — white text on the blur-on fill must stay readable (fill bottom alpha ≥ .50 under the content area).
5. **Click-through and hover** — clipping the window to a region must not break the wake strip, `HIT_MARGIN` hover tolerance, or right-click quit.

---

### Task 1: Shared notch geometry (pure Rust)

**Files:**
- Create: `src/geometry.rs`
- Modify: `src/main.rs` (add `mod geometry;`)

**Interfaces:**
- Produces:
  - `pub struct Radii { pub ear: f32, pub bottom: f32 }`
  - `pub fn radii(notch_height: f32) -> Radii` — logical px. Formula (Slint will mirror it in Task 4): `wake = clamp((h-4)/20, 0, 1)`, `expand = clamp((h-36)/96, 0, 1)`, `ear = 0.5 + 7.5*wake + 8*expand`, `bottom = min(2 + 13*wake + 15*expand, max(0.5, (h - ear) * 0.94))`.
  - `pub fn outline(window_width: f32, notch_width: f32, notch_height: f32, scale: f32, arc_steps: usize, bleed: f32) -> Vec<(i32, i32)>` — closed polygon in physical px, window coordinates, clockwise from the left ear's top point: left ear arc (concave), left side, bottom-left arc, bottom edge, bottom-right arc, right side, right ear arc. `bleed` (logical px) grows the shape outward on the sides and bottom only (top stays at y = 0).

- [ ] **Step 1: Write the failing tests** in `src/geometry.rs` `#[cfg(test)] mod tests`:
  - `radii_stealth`: `radii(4.0)` → `ear = 0.5`, `bottom = 2.0` — assert with 1e-3 tolerance (all radii tests).
  - `radii_compact`: `radii(28.0)` → `ear = 8.0`, `bottom = 15.0`.
  - `radii_expanded`: `radii(172.0)` → `ear = 16.0`, `bottom = 30.0`.
  - `outline_is_symmetric`: for `outline(540.0, 476.0, 172.0, 1.0, 8, 0.0)`, for every point `(x, y)` there is a point `(540 - x, y)` (±1 px).
  - `outline_bounds`: same call → min x = `(540-476)/2 - 16 = 16`, max x = `524`, min y = `0`, max y = `172` (±1).
  - `outline_scales`: `outline(540.0, 476.0, 172.0, 1.5, 8, 0.0)` max y = `258` (±1).
  - `outline_bleed`: with `bleed = 1.0` at scale 1, max y = `173`, min y still `0`.
- [ ] **Step 2: Run** `cargo test geometry` → FAIL (`cannot find function radii`).
- [ ] **Step 3: Implement** `radii` and `outline` (arcs sampled with `arc_steps` segments each; round to nearest i32 after scaling).
- [ ] **Step 4: Run** `cargo test geometry` → PASS; `cargo clippy --all-targets -- -D warnings` clean.
- [ ] **Step 5: Commit** `feat(geometry): shared notch silhouette radii and outline polygon`.

### Task 2: Native backdrop blur clipped to the silhouette (spike + integration)

**Files:**
- Create: `src/backdrop.rs`
- Modify: `src/window_ext.rs` (`OverlayWindow::attach` ~L120-170, MORPH tick ~L702-713), `src/main.rs` (`mod backdrop;`), `Cargo.toml` only if a Win32 feature is missing.

**Interfaces:**
- Consumes: `geometry::outline`.
- Produces:
  - `pub struct Backdrop` (owns `HWND`, `enabled: bool`, `last_key: Option<(i32, i32, i32)>`).
  - `pub fn Backdrop::enable(hwnd: HWND) -> Backdrop` — enabled only if: env `KRIPTON_BACKDROP` is not `off`; registry `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize\EnableTransparency` ≠ 0; `SetWindowCompositionAttribute` resolves from `user32.dll` via `GetProcAddress` and returns success for `ACCENT_ENABLE_ACRYLICBLURBEHIND` (4) with gradient colour `0x01000000` (tint is drawn by Slint, not DWM).
  - `pub fn Backdrop::is_enabled(&self) -> bool`.
  - `pub fn Backdrop::update(&mut self, window_width: f32, notch_width: f32, notch_height: f32, scale: f32)` — no-op when disabled or when the key `(round(w*scale), round(h*scale), round(window_width*scale))` is unchanged; otherwise builds `geometry::outline(.., arc_steps = 8, bleed = 1.0)`, `CreatePolygonRgn(.., WINDING)`, `SetWindowRgn(hwnd, rgn, true)` (the OS owns the region afterwards; do not delete it).
  - `pub fn key_changed(prev: Option<(i32,i32,i32)>, next: (i32,i32,i32)) -> bool` (pure, testable).
  - `pub fn should_enable(env_backdrop: Option<&str>, enable_transparency: Option<u32>) -> bool` (pure; `enable` calls it before touching DWM). Missing registry value counts as enabled.

- [ ] **Step 1: Write the failing tests:**
  - `key_changed_skips_identical_frames`: `key_changed(Some((476,172,540)), (476,172,540)) == false`, `key_changed(None, (476,172,540)) == true`, `key_changed(Some((476,172,540)), (477,172,540)) == true`.
  - `should_enable_respects_env_and_transparency`: `should_enable(Some("off"), Some(1)) == false`, `should_enable(None, Some(0)) == false`, `should_enable(None, Some(1)) == true`, `should_enable(None, None) == true`, `should_enable(Some("on"), Some(1)) == true`.
- [ ] **Step 2: Run** `cargo test backdrop` → FAIL.
- [ ] **Step 3: Implement** `key_changed`, `Backdrop::enable`, `update` as specified. In `attach`, create the backdrop after the existing exstyle/DWM setup and store it on `OverlayWindow`; call `app.set_native_blur(backdrop.is_enabled())`. In the MORPH tick, call `backdrop.update(..)` every tick (window width from `GetWindowRect`, scale from `app.window().scale_factor()`), and also once in `apply_mode` so the first frame is clipped.
- [ ] **Step 4: Run** `cargo test backdrop` → PASS; `cargo build`.
- [ ] **Step 5: Spike gate (manual, record result in the commit body).** `cargo run` at 100% and 150% scale over a busy wallpaper. GO if all hold: blur visible only inside the silhouette; no flicker while expanding/collapsing; wake strip, hover and right-click quit still work. If blur does not appear while `WS_EX_LAYERED` is set, retry with `WS_EX_LAYERED` removed in `attach` and rely on the region for click-through outside the shape (keep `WS_EX_TRANSPARENT` toggling only if it still works without layered); keep whichever variant passes. NO-GO → leave `enable` returning disabled (fallback tint) and report to the user before continuing.
- [ ] **Step 6: Commit** `feat(window): acrylic backdrop clipped to the notch silhouette`.

### Task 3: Liquid Glass tokens and primitives (Slint)

**Files:**
- Modify: `ui/theme.slint`, `ui/components.slint`, `ui/appwindow.slint` (declare `in property <bool> native-blur: false;`)

**Interfaces:**
- Produces in `ui/theme.slint`: `Theme` gains `glass-fill-top`, `glass-fill-bottom` (blur-on values), `tint-fill-top`, `tint-fill-bottom` (fallback), `rim-bottom`, `rim-side`, `spec-bloom`, `chip`, `chip-hover`, `chip-border`, `chip-highlight`, `primary`, `on-primary`, `primary-glow`, `lens`, `lens-border`, `lens-highlight`, `well`, `well-border`, `ink-secondary`, `accent-music`, `accent-focus`, `accent-water`, `accent-water-deep`, `accent-todo`, `accent-power` — values from Global Constraints.
- Produces in `ui/components.slint` (all keep press scale 0.92 + spring release, hover via standard curve):
  - `GlassChip inherits Rectangle` — `in text`, `in icon-kind`, `in enabled`, `in danger-hover`, `callback clicked`; height-driven capsule.
  - `GlassPrimary inherits Rectangle` — same inputs as `GlassChip`; white capsule, dark ink.
  - `GlassLens inherits Rectangle` — `in selected: bool`; draws lens when selected, transparent (hover `#FFFFFF14`) otherwise; animates fill/border with spring.
  - `GlassWell inherits Rectangle` — container, `in radius`.
  - `GlassTrack inherits Rectangle` — `in fraction: float`, `in fill: color`, `in glow: color`; well + filled bar with drop-shadow glow.
  - Existing `GlassPillButton`, `GlassIconButton`, `GlassSurface` stay until Task 7 so the build stays green.

- [ ] **Step 1: Add the tokens and primitives** exactly as listed (Slint has no unit tests here; the compile in Step 2 and the visual checks in Tasks 4–6 are the gate).
- [ ] **Step 2: Run** `cargo build` → PASS.
- [ ] **Step 3: Commit** `feat(ui): liquid glass tokens and chip/primary/lens/well/track primitives`.

### Task 4: Shell — silhouette, header, dock

**Files:**
- Modify: `ui/appwindow.slint`

**Interfaces:**
- Consumes: Task 3 primitives and tokens; `native-blur`; `lyrics-glow-color` (already the album dominant colour, set in `src/window_ext.rs` `poll_media`).

- [ ] **Step 1: Silhouette.** Replace `ear-radius`/`bottom-radius` derivations with the Task 1 formula verbatim. Fill = `native-blur ? glass-fill-* : tint-fill-*`. Rim Path stroke: sides `rim-side`, bottom `rim-bottom` (vertical gradient). Remove any outer drop shadow on the silhouette (the window region would clip it). Add the top-left `spec-bloom` radial layer inside `notch`.
- [ ] **Step 2: Music colour bleed.** When `active-page == 0 && has-album-art`, a radial glow of `lyrics-glow-color` at 55% opacity, left side, behind content (mockup position: left −40, top 20, 260×200).
- [ ] **Step 3: Header** per mockup: orb 16, title 13/600, date 10.5 secondary, battery glyph + % 10.5/600, clock 12/600, collapse = `GlassChip` 20×20 with chevron.
- [ ] **Step 4: Dock.** `GlassWell` 26px capsule, 5 tabs as `GlassLens` (22px tall, 30px min, 8px h-padding); selected shows icon + label (11/600), others icon only; keep the existing scroll-to-switch handler.
- [ ] **Step 5: Run** `cargo build`; `cargo run` and compare the header/dock against the mockup at 100%.
- [ ] **Step 6: Commit** `feat(ui): liquid glass shell, header and lens dock`.

### Task 5: Pages

**Files:**
- Modify: `ui/pages/music.slint`, `ui/pages/focus.slint`, `ui/pages/water.slint`, `ui/pages/shelf.slint`, `ui/pages/todo.slint`

**Interfaces:**
- Consumes: Task 3 primitives; existing page `in`/`callback` properties are unchanged (no Rust changes).

- [ ] **Step 1: Music** — art 72×72 r16 with inner highlight and coloured shadow; title 13.5/600 + artist 11 secondary; `Lyrics` chip + open-source chip (22px); seek = `GlassTrack` 5px with `accent-music` (or `lyrics-glow-color` when art present), times 10 secondary; transport = chip 28 / primary 34 / chip 28 centred; wave bars right in accent. Lyrics mode keeps its layout but adopts the same tokens.
- [ ] **Step 2: Focus** — ring 90 (track `#FFFFFF24` 6px, progress `accent-focus` with glow), time 19/600 + "remaining" 9.5; title row; preset segmented control = `GlassWell` with 4 `GlassLens` cells (selected shows "25 min"); row: Start/Pause `GlassPrimary`, Reset `GlassChip`, −5/+5 chips 28.
- [ ] **Step 3: Water** — vessel 46×90 capsule well, fill `accent-water`→`accent-water-deep` with top highlight; amount 18/600 + "of 2,000 ml"; undo chip 24; `GlassTrack` 6px; three 30px buttons with the middle preset (250) as `GlassPrimary`.
- [ ] **Step 4: Shelf** — header "N items · drop files here" + Clear chip 20; tiles as chip-styled cards r14 in a 4-column grid with icon/thumbnail, name 10.5/600, size 9.5 secondary; keep nav and remove behaviour.
- [ ] **Step 5: To-do** — progress well 52×5 in `accent-todo`, "x of y done", Clear done chip 18; rows 24 r12 (hover `#FFFFFF0F`), checkbox 15 circle (done = filled `accent-todo` + dark check + glow), done text secondary + strike; input = `GlassWell` capsule 26 + `GlassPrimary` plus 26.
- [ ] **Step 6: Run** `cargo build`; `cargo run`, walk all 5 pages against the mockup.
- [ ] **Step 7: Commit** `feat(ui): rebuild five pages in liquid glass`.

### Task 6: Compact pill and HUDs

**Files:**
- Modify: `ui/compact.slint`, `ui/hud.slint`, `ui/appwindow.slint` (pass `has-album-art`, `album-art`, `lyrics-glow-color` into `CompactView`)

**Interfaces:**
- Produces: `CompactView` gains `in property <bool> has-album-art`, `in property <image> album-art`, `in property <color> glow-color`.

- [ ] **Step 1: Compact** — 3-column grid (left / clock 13/600 / right). Idle: orb + battery %. Playing: 18×18 r5 album thumbnail on the left (orb when no art), wave in accent on the right, colour bleed behind the left third. Focus: orb + chip capsule with 6px `accent-focus` dot and countdown. Stealth filament unchanged.
- [ ] **Step 2: HUDs** — headphone: 34 chip circle with icon, title 12.5/600 + status 10.5 secondary, 30px ring with % inside. Charging: 32 circle in `accent-power` 22% with bolt, "Charging" + status, `GlassTrack` in `accent-power`, % 15/600, green bleed on the left.
- [ ] **Step 3: Run** `cargo build`; trigger HUDs (plug charger, connect headphones) and check against the mockup.
- [ ] **Step 4: Commit** `feat(ui): liquid glass compact pill and hardware HUDs`.

### Task 7: Cleanup, docs, full verification

**Files:**
- Modify: `ui/components.slint` (delete `GlassPillButton`, `GlassIconButton`, `GlassSurface` once `grep` shows no users), `ui/theme.slint` (delete tokens with no users), `README.md` (design section: Liquid Glass + backdrop fallback + `KRIPTON_BACKDROP=off`), `DIMENSIONS.md` (radii table from Task 1).

- [ ] **Step 1: Remove dead components/tokens**; `cargo build`.
- [ ] **Step 2: Update docs.**
- [ ] **Step 3: Full check:** `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` → all pass.
- [ ] **Step 4: Manual matrix:** scale 100% and 150%; transparency effects on and off (Settings › Personalization › Colors); `KRIPTON_BACKDROP=off`; bright and dark wallpaper; quick hover in/out during the spring; every page, compact (idle/playing/focus), both HUDs. Each Review Focus item must hold.
- [ ] **Step 5: Commit** `chore(ui): remove legacy glass components and document liquid glass`.

## Outcome of Task 2 (2026-12-04)

NO-GO. On Windows 11 (build 26300, 150% scale) neither `SetWindowCompositionAttribute` acrylic (renders black on the OpenGL window) nor `DWMWA_SYSTEMBACKDROP_TYPE` (real blur, but over the whole window rectangle; also grey on a never-active window) can be clipped by `SetWindowRgn`. User decision: continue Tasks 3–7 with the dense tint; `native-blur` stays `false`. A capture-and-blur source may be tried later as a separate piece of work.
