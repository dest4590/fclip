# FClip Design System

## 1. Visual Identity
- **Direction**: Compact, professional, dark-first native desktop application inspired by Linear (navigation & typography), DaVinci Resolve (timeline ergonomics), Medal.tv (gaming media library), and SteelSeries GG Moments (quick clipping).
- **Principles**: Neutral charcoal surfaces, one restrained accent color, clear surface separation via 1px borders, high information density without clutter, large media previews, zero decorative gradients or emoji icons.

## 2. Color Tokens (Dark Theme Primary)
- **Surfaces**:
  - `BG_BASE`: `#0F1115` (App background)
  - `BG_SURFACE`: `#161920` (Sidebar, panels, inspector)
  - `BG_ELEVATED`: `#1E222B` (Cards, inputs, hover states)
  - `BG_OVERLAY`: `#252A36` (Modals, context menus, tooltips)
- **Borders**:
  - `BORDER_SUBTLE`: `#262B36` (1px structural dividers)
  - `BORDER_STRONG`: `#353C4A` (Focused inputs, active cards)
- **Text**:
  - `TEXT_PRIMARY`: `#F0F2F5`
  - `TEXT_SECONDARY`: `#9CA3AF`
  - `TEXT_MUTED`: `#6B7280`
- **Accent & Semantic**:
  - `ACCENT_PRIMARY`: `#3B82F6` (Restrained electric blue for primary actions like Save Clip, active nav, playhead)
  - `STATUS_RECORDING`: `#EF4444` (Live recording dot)
  - `STATUS_READY`: `#10B981` (Replay ready / valid)
  - `STATUS_WARNING`: `#F59E0B` (Partial / capability warning)

## 3. Typography & Spacing Scale
- **Font**: System sans-serif for UI, monospace (`JetBrains Mono` / egui monospace) for timecodes (`MM:SS.ms`) and durations.
- **Scale**: `11px` (micro/badges), `12px` (body/controls), `13px` (labels), `16px` (section headers), `20px` (page titles).
- **Spacing**: `4px` (tight), `8px` (compact), `12px` (standard), `16px` (section), `24px` (page padding).
- **Radii**: `4px` (buttons, inputs, badges), `6px` (cards, thumbnails), `8px` (modals).
- **Control Heights**: `28px` (compact toolbar), `32px` (standard button/input).
