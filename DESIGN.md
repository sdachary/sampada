# Design System: Sampada — Household Finance OS

> **Generated from codebase analysis** — This DESIGN.md encodes the existing premium design language of sampada/frontend for Stitch screen generation. Every token, component behavior, and motion spec is derived from the live implementation.

---

## 1. Visual Theme & Atmosphere

**Density:** Daily App Balanced (5/10) — generous whitespace in data views, tighter in dashboards  
**Variance:** Offset Asymmetric (7/10) — editorial split layouts, staggered reveals, intentional asymmetry in hero/comparison sections  
**Motion:** Fluid CSS (6/10) — spring physics throughout, perpetual micro-interactions on cards, no cinematic choreography

**Atmosphere Description:**  
A warm, paper-ledger aesthetic that feels like a well-organized financial journal. The light theme uses warm cream/ochre tones (#f7f1de family) with coral accent — evoking a leather-bound ledger on a walnut desk. Dark theme shifts to deep midnight indigo (#0f0e1a) with brighter coral — a ledger viewed under a desk lamp at night. Every element occupies its own clean spatial zone; no overlapping, no absolute stacking. The interface feels calm but alive: cards breathe on hover, numbers count up on scroll, progress bars fill with spring easing. It's a financial app that doesn't feel cold or corporate — it feels personal, trustworthy, and quietly premium.

---

## 2. Color Palette & Roles

All colors defined in **OKLCH** for perceptual uniformity. Light theme = warm paper ledger. Dark theme = midnight ledger.

### Light Theme (Default)
| Role | OKLCH | Hex (approx) | Usage |
|------|-------|--------------|-------|
| **Canvas** | `oklch(0.965 0.015 85)` | `#f7f1de` | Primary background — warm paper |
| **Elevated** | `oklch(0.98 0.01 85)` | `#faf9f7` | Card surfaces, modals |
| **Deep** | `oklch(0.92 0.02 85)` | `#efe7d2` | Hover/active states, subtle depth |
| **Ink** | `oklch(0.12 0.015 85)` | `#15140f` | Primary text, headings |
| **Ink Soft** | `oklch(0.25 0.015 85)` | `#2a2620` | Secondary text, labels |
| **Ink Muted** | `oklch(0.45 0.02 85)` | `#5a5448` | Descriptions, metadata |
| **Ink Faint** | `oklch(0.55 0.015 85)` | `#6e6858` | Placeholders, disabled — **AA on canvas** |
| **Accent (Coral)** | `oklch(0.58 0.22 25)` | `#ed6f5c` | **Single accent** — CTAs, links, focus rings, financial "out" values |
| **Accent Soft** | `oklch(0.68 0.18 25)` | `#f08e7c` | Hover states, progress fills |
| **Accent BG** | `oklch(0.88 0.08 25 / 0.15)` | transparent coral | Tag backgrounds, icon containers |
| **Success (Emerald)** | `oklch(0.48 0.15 155)` | `#2d7d6a` | Financial "in" values, success states |
| **Warning (Amber)** | `oklch(0.55 0.18 85)` | `#9a6700` | Warnings, attention states |
| **Danger (Deep Red)** | `oklch(0.52 0.22 25)` | `#b3402f` | Destructive actions, debt values |
| **Border** | `oklch(0.25 0.01 85 / 0.1)` | subtle warm | Card borders, dividers |
| **Border Soft** | `oklch(0.25 0.01 85 / 0.05)` | hairline | Subtle dividers, table lines |

### Dark Theme (`[data-theme="dark"]`)
| Role | OKLCH | Hex (approx) | Usage |
|------|-------|--------------|-------|
| **Canvas** | `oklch(0.09 0.015 260)` | `#0f0e1a` | Deep midnight background |
| **Elevated** | `oklch(0.12 0.01 260)` | `#16131a` | Card surfaces |
| **Deep** | `oklch(0.16 0.015 260)` | `#1e1a2a` | Hover/active |
| **Ink** | `oklch(0.97 0.01 85)` | `#faf9f7` | Primary text (near-white) |
| **Ink Soft** | `oklch(0.85 0.01 85)` | `#d9d5cc` | Secondary text |
| **Ink Muted** | `oklch(0.65 0.015 85)` | `#a59d90` | Descriptions |
| **Ink Faint** | `oklch(0.55 0.01 85)` | `#8c8478` | Placeholders |
| **Accent (Coral)** | `oklch(0.62 0.22 25)` | `#f08e7c` | Brighter for dark contrast |
| **Success (Emerald)** | `oklch(0.6 0.15 155)` | bright emerald | Financial in |
| **Warning** | `oklch(0.7 0.18 85)` | bright amber | Warnings |
| **Danger** | `oklch(0.6 0.22 25)` | bright red | Destructive |

### Mandatory Constraints (Enforced)
- **Maximum 1 accent color** (coral). Saturation < 80% in both themes.
- **No AI Purple/Blue Neon** — banned entirely.
- **No pure black** (`#000000`) — use Ink (light) / near-white (dark).
- **Single palette** — no warm/cool gray fluctuation. All neutrals derive from the 85° hue (warm paper).
- **Financial semantics** — Emerald = money in / positive. Coral = money out / negative / primary action. Never swap.

---

## 3. Typography Rules

### Font Stacks
| Role | Font | Fallback | Usage |
|------|------|----------|-------|
| **Display/Headlines** | `Inter Tight` | `-apple-system, system-ui, sans-serif` | All headings, hero text, large numbers |
| **Body/UI** | `Inter` | `-apple-system, system-ui, sans-serif` | Body copy, buttons, inputs, labels |
| **Serif Accent** | `Playfair Display` | `Georgia, serif` | **Only** for editorial moments (hero "negative", feature numbers) |
| **Mono/Financial** | `JetBrains Mono` | `Fira Code, monospace` | All numbers, currency, tabular data, code |

### Fluid Type Scale (clamp-based)
| Token | Clamp (min, preferred, max) | Approx Range |
|-------|----------------------------|--------------|
| `--text-2xs` | `clamp(0.6875rem, 0.66rem + 0.125vw, 0.75rem)` | 11–12px |
| `--text-xs` | `clamp(0.75rem, 0.725rem + 0.125vw, 0.8125rem)` | 12–13px |
| `--text-sm` | `clamp(0.8125rem, 0.7875rem + 0.125vw, 0.875rem)` | 13–14px |
| `--text-base` | `clamp(0.875rem, 0.85rem + 0.125vw, 0.9375rem)` | 14–15px |
| `--text-md` | `clamp(1rem, 0.975rem + 0.125vw, 1.0625rem)` | 16–17px |
| `--text-lg` | `clamp(1.125rem, 1.0875rem + 0.1875vw, 1.25rem)` | 18–20px |
| `--text-xl` | `clamp(1.25rem, 1.2rem + 0.25vw, 1.375rem)` | 20–22px |
| `--text-2xl` | `clamp(1.5rem, 1.425rem + 0.375vw, 1.75rem)` | 24–28px |
| `--text-3xl` | `clamp(2rem, 1.875rem + 0.625vw, 2.5rem)` | 32–40px |
| `--text-4xl` | `clamp(2.5rem, 2.25rem + 1.25vw, 3.5rem)` | 40–56px |
| `--text-5xl` | `clamp(3rem, 2.5rem + 2.5vw, 5rem)` | 48–80px |

### Weights & Spacing
- **Weights:** 400 (normal), 500 (medium), 600 (semibold), 700 (bold)
- **Line heights:** tight 1.1, snug 1.3, normal 1.5, relaxed 1.6, loose 1.8
- **Tracking:** tight -0.03em, snug -0.015em, normal 0, wide 0.02em, wider 0.04em, widest 0.08em

### Hierarchy Rules
- Headlines use **weight + tracking**, not just size. `--text-5xl` + `weight:700` + `tracking:-0.03em` = hero.
- Body max **65ch** line width (enforced by container `max-w-[1024px]`).
- **Serif banned in dashboards/data views** — only in hero editorial moments.
- **All financial numbers** → `font-variant-numeric: tabular-nums` + `font-family: var(--font-mono)`.

### Banned
- `Inter` for display (use `Inter Tight`)
- Generic serifs (`Times New Roman`, `Georgia`, `Garamond`, `Palatino`) — only `Playfair Display` allowed
- Pure black text
- More than 2 font families on a screen

---

## 4. Component Stylings

### Buttons
| Variant | Base | Hover | Active | Focus Ring |
|---------|------|-------|--------|------------|
| **Primary** | Coral fill, Ink text | Accent Soft, -1px Y | Scale 0.98 | Coral ring (40% opacity) |
| **Secondary** | Ghost + border | Border → Ink | Scale 0.98 | Ink ring |
| **Ghost** | Transparent, border | Border → Ink | Scale 0.98 | Ink ring |
| **Outline** | Transparent, border | Border → Accent | Scale 0.98 | Accent ring |
| **Glass** | Glassmorphism bg | Border → Accent | Scale 0.98 | Accent ring |
| **Danger** | Danger fill | Danger Soft | Scale 0.98 | Danger ring |
| **Success** | Success fill | Success Soft | Scale 0.98 | Success ring |

**Behavior:**
- Default trailing arrow on primary (`M5 12h14 M12 5l7 7-7 7`)
- Loading state: spinner (31.4 dasharray) + `aria-busy`
- Heights: sm 32px, base 40px, lg 48px, xl 56px (via `--btn-h-*`)
- **Tactile push:** `transform: translateY(-1px)` on hover, `scale(0.98)` on active
- **No outer glow, no custom cursors**

### Cards — Double-Bezel Architecture (Primary Pattern)
```
<card-shell>
  <card-core [padding]>  ← content here
  </card-core>
</card-shell>
```

| Variant | Description | Shadow | Border | Hover |
|---------|-------------|--------|--------|-------|
| **shell (default)** | Double bezel, elevated core | `--shadow-card` | `--color-border` | `translateY(-2px)` + `--shadow-card-hover` |
| **shell-interactive** | Shell + hover lift + color bleed | `--shadow-card` | `--color-border` | Background bleed (color → 5% opacity) |
| **shell-elevated** | Deeper shadow | `--shadow-card-hover` | `--color-border` | `--shadow-card-active` |
| **shell-glass** | Glassmorphism core | `--glass-shadow` | `--glass-border` | Border → accent |
| **shell-bordered** | Stronger border | `--shadow-card` | `--color-border-strong` | Border → accent |

**Padding tokens:** `--card-padding-sm` (12px), `--card-padding-base` (16px), `--card-padding-lg` (24px), `--card-padding-xl` (32px)

**Legacy single-layer cards** (`card--default`, `card--elevated`, `card--glass`) kept for backward compat — **new work uses shell**.

### Inputs / Forms
- **Label above input**, helper text optional, error text below
- Standard gap: `--space-2` (8px) between label/input, `--space-3` (12px) between fields
- Heights: sm 32px, base 40px, lg 48px (via `--input-h-*`)
- Focus: `border-color: var(--ink)` + `outline: none`
- Placeholder: `var(--ink-faint)`
- **No floating labels**

### Loading States
- **Skeletal shimmer** matching exact layout dimensions (`.skeleton` class)
- Gradient: `linear-gradient(90deg, var(--line) 25%, var(--line-soft) 37%, var(--line) 63%)`
- Animation: 1.5s ease-in-out infinite, 200% background-size
- **No circular spinners** except button loading

### Empty States
- Composed illustrations (`.empty-state` + `.empty-state .glyph`)
- Centered, 48px vertical padding, `text-muted` copy
- Action button below description
- **Never just "No data" text**

### Progress / Financial
- Height: 6px, radius 3px
- Fill: coral (out) / emerald (in) — semantic colors
- Transition: 0.4s ease on width change
- **Tabular numerals always**

### Badges / Tags
- Pill radius (9999px), 11px, weight 500
- Default: `--line-soft` bg + `--ink-mute` text
- Coral: `--coral-bg` + `--coral`
- Green: `--emerald-bg` + `--emerald`

---

## 5. Layout Principles

### Grid-First Responsive Architecture
- **CSS Grid > Flexbox** — never `calc()` percentage hacks
- **Mobile-first** breakpoints: 640 / 768 / 1024 / 1280 / 1536px
- **Container:** `max-width: 1024px` centered (`mx-auto px-4 lg:px-6`)
- **Full-height:** `min-h-[100dvh]` — **never** `h-screen` (iOS Safari jump)

### Hero / Section Patterns
| Pattern | When | Rules |
|---------|------|-------|
| **Editorial Split** | Hero, major sections | Asymmetric grid (1fr / 1fr), text left, visual right. **Centered banned** when variance > 4. |
| **Z-Axis Cascade** | Multi-stage flows (Debt→Zero→Wealth) | 3-col grid, each card has color bleed on hover (absolute inset, opacity transition) |
| **Feature Grid** | Feature lists | 2-col desktop → 1-col mobile (`minmax(170px,1fr)`), staggered Reveal (100ms base + 80ms/index) |
| **Comparison Table** | Feature comparison | Desktop: full table. Mobile: horizontal scroll with sticky first col |

### Spacing Philosophy
- **Base unit:** 4px (`--space-1`)
- **Exponential scale:** 4, 8, 12, 16, 20, 24, 28, 32, 40, 48, 64, 80, 96, 128px
- **Fluid sections:** `clamp(2rem, 1.5rem + 2.5vw, 3rem)` etc.
- **Generous internal padding** on cards (16–24px base)
- **Section gaps:** `clamp(3rem, 8vw, 6rem)` — massive breathing room

### Responsive Rules (Non-Negotiable)
- **< 768px:** All multi-col → single column. **No exceptions.**
- **No horizontal overflow** on mobile — critical failure if present
- **Typography scales** via `clamp()` — body minimum 1rem/14px
- **Touch targets:** minimum 44px tap area
- **Inline hero images** (coin canvas) stack below headline on mobile
- **Navigation:** Desktop horizontal → mobile bottom fixed bar (safe-area aware)

---

## 6. Motion & Interaction

### Spring Physics (Default)
| Token | Cubic-Bezier | Usage |
|-------|--------------|-------|
| `--ease-spring` | `cubic-bezier(0.34, 1.56, 0.64, 1)` | **Default** — all interactive elements, card hover, progress fills |
| `--ease-spring-gentle` | `cubic-bezier(0.25, 1, 0.5, 1)` | Micro-interactions (tag hover, icon scale) |
| `--ease-spring-snappy` | `cubic-bezier(0.2, 1.6, 0.3, 1)` | Quick feedback (button press) |
| `--ease-expo-out` | `cubic-bezier(0.19, 1, 0.22, 1)` | **Entrances ≥ 480ms** (Reveal, PageTransition) |
| `--ease-out` | `cubic-bezier(0, 0, 0.2, 1)` | Exits ≤ 200ms |

### Durations
| Token | Value | Usage |
|-------|-------|-------|
| `--duration-instant` | 0ms | Reduced motion |
| `--duration-fast` | 120ms | Color transitions, opacity |
| `--duration-base` | 200ms | Default transform, shadow |
| `--duration-slow` | 320ms | Card hover lift |
| `--duration-slower` | 480ms | Reveal entrance |
| `--duration-slowest` | 640ms | Hero-scale entrances |

### Motion Patterns
| Pattern | Implementation | Reduced Motion |
|---------|----------------|----------------|
| **Reveal (fade-up)** | `initial: {opacity:0, y:12}` → `animate: {opacity:1, y:0}` + `transition: {duration: 0.48, ease: expo-out, delay: stagger}` | Final state instantly |
| **Count Up** | `ease-out cubic (1 - (1-t)³)` on scroll into view | Final value immediately |
| **Page Transition** | Fade 120ms ease-out, keyed by pathname | No transition |
| **Card Hover** | `translateY(-2px)` + shadow escalation (spring) | No hover effect |
| **Progress Fill** | Width transition 0.4s ease | Instant |
| **Perpetual Micro-Loops** | Coin float (7px, 3s ease-in-out), shimmer (1.5s), pulse (2.4s) | `prefers-reduced-motion: reduce` → `animation: none` |

### Staggered Orchestration
- **Base delay:** 100ms (0.1s)
- **Per-item increment:** 80ms (0.08s)
- **Feature cards:** `delay = 0.1 + index * 0.08`
- **Arc stages:** `delay = 0.15 + index * 0.08`
- **Never mount lists instantly** — always cascade

### Performance Rules
- **Animate only:** `transform`, `opacity` (GPU-accelerated)
- **Never animate:** `top`, `left`, `width`, `height`, `margin`, `padding`
- **Grain/noise** on fixed pseudo-elements only
- **Isolate heavy animations** in Client Components (Next.js) / lazy-loaded islands

---

## 7. Anti-Patterns (Banned)

Encode these as **explicit NEVER DO rules** for Stitch generation:

### Visual
- ❌ **Emojis** anywhere — use Lucide icons or SVG glyphs
- ❌ **Inter** for display text — `Inter Tight` only
- ❌ **Generic serifs** (`Times`, `Georgia`, `Garamond`) — `Playfair Display` only for editorial
- ❌ **Pure black** (`#000000`) — Ink / near-white
- ❌ **Neon/outer glow shadows** — spring transform only
- ❌ **Oversaturated accents** — coral ≤ 80% chroma
- ❌ **Excessive gradient text** on large headers
- ❌ **Custom mouse cursors**
- ❌ **Overlapping elements** — clean spatial separation always
- ❌ **3-column equal card grids** — use asymmetric, zig-zag, or horizontal scroll
- ❌ **Centered Hero sections** (variance > 4) — force split/asymmetric

### Copy
- ❌ **Generic names** ("John Doe", "Acme Corp", "Nexus")
- ❌ **Fake round numbers** ("99.99%", "50% improvement", "10x faster")
- ❌ **AI copywriting clichés** — "Elevate", "Seamless", "Unleash", "Next-Gen", "Revolutionize", "Transform"
- ❌ **Filler UI text** — "Scroll to explore", "Swipe down", scroll arrows, bouncing chevrons
- ❌ **Broken image links** — use `picsum.photos` or SVG placeholders

### Financial-Specific
- ❌ **Non-tabular numerals** in financial data
- ❌ **Swapped semantic colors** (emerald for debt, coral for income)
- ❌ **Floating currency symbols** — always `₹` prefix, 2 decimals
- ❌ **Generic "Save" buttons** — use specific actions ("Add Transaction", "Create Budget")

### Technical
- ❌ **`h-screen`** for full height — `min-h-[100dvh]`
- ❌ **`calc()` percentage hacks** for layout — CSS Grid
- ❌ **Inline styles** for tokens — use utility classes (`.p-4`, `.text-accent`, etc.)
- ❌ **Hardcoded breakpoints** — use `--bp-*` tokens
- ❌ **Animation on layout properties** — transform/opacity only

---

## 8. Stitch Generation Guidance

### When Generating New Screens
1. **Start with atmosphere** — match the "warm paper ledger" mood
2. **Use the token system** — every color, space, radius, duration from this doc
3. **Default to shell cards** — double-bezel architecture for all new cards
4. **Apply Reveal stagger** — 100ms base + 80ms/item for any list
5. **Financial data = mono + tabular** — always
6. **Single CTA per screen** — max one primary button
7. **Asymmetric hero** — split layout, text left, visual right
8. **Respect reduced motion** — all animations behind `prefers-reduced-motion`

### Component Mapping for Stitch
| Stitch Request | Use This Pattern |
|----------------|------------------|
| "Primary button" | `.btn.btn--primary` + trailing arrow |
| "Card" | `.card-shell.card-core--pad-lg` (interactive if clickable) |
| "Input field" | `.input` + label above |
| "Financial number" | `.fin` (mono + tabular-nums) |
| "Hero section" | Editorial split grid, `max-w-[1024px]`, H1 `font-display text-5xl tracking-tight` |
| "Feature grid" | `.stat-grid` (auto-fit minmax 170px) + Reveal stagger |
| "Progress bar" | `.progress` + `.progress-fill` (coral/emerald semantic) |
| "Empty state" | `.empty-state` + `.glyph` + action button |
| "Loading" | `.skeleton` matching layout dimensions |

### Design System Upload
Use `tools.stitch.upload_design_md` with this file as `designMd` to seed the Stitch project, then iterate with `generate_screen_from_text` / `edit_screens` / `apply_design_system`.

---

## 9. Current Implementation Status (Audit Snapshot)

| Area | Status | Notes |
|------|--------|-------|
| **Color System** | ✅ Complete | OKLCH, dual theme, semantic aliases |
| **Typography** | ✅ Complete | Fluid clamp, 4 fonts, financial mono |
| **Spacing** | ✅ Complete | 4px base, exponential + fluid |
| **Motion** | ✅ Complete | Spring physics, stagger, reduced motion |
| **Components** | ✅ Complete | Shell cards, glass, all variants |
| **Layout** | ✅ Complete | Grid-first, mobile-first, 1024px container |
| **Dark Mode** | ✅ Complete | `[data-theme="dark"]` on root |
| **A11y** | ⚠️ Partial | Focus rings OK, needs AA audit on faint text |
| **Design Tokens Doc** | ✅ This file | Single source of truth |

**Known Gaps for Stitch Iteration:**
1. Faint text (`--ink-faint` / `--color-fg-faint`) is AA on canvas but **not AAA** — consider bumping contrast for body copy
2. No formal focus-visible outline on all interactive elements (only buttons/inputs)
3. Chart color palette uses only 4 semantic colors — expand for multi-series
4. No formal icon system doc — Lucide used ad-hoc
5. Print stylesheet missing

---

*Generated 2026-12-08 from sampada/frontend codebase analysis. This DESIGN.md is the single source of truth for Stitch screen generation.*