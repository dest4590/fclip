# FClip UX Design System

## Principles
- **Gaming-first**: Users see their detected game, recording status, replay readiness, hotkey, and recent highlights—not raw encoder/process jargon.
- **Compact & Native**: Built on FClip's existing `MonetTheme` and `egui` components without excessive nested cards, decorative gradients, or oversized headers.
- **Non-intrusive**: Gameplay notifications never steal focus.

## Navigation
Sidebar tabs:
- **Home** (Dashboard): Active game & session status, instant replay readiness, audio status, quick controls, recent clips, recent sessions, storage summary, actionable error banners.
- **Clips**: Independent clips with game filter, search, sort, multi-select, bulk actions, favorites filter.
- **Sessions**: Full gaming sessions showing game, duration, date, file size, highlight count, recording status, and drill-down into session recording + markers + associated clips.
- **Favorites**: Starred clips and sessions.
- **Settings**: Capture, Audio, Hotkeys, Games, Storage & Retention, Appearance.

## Editor 2.0 Workspace
Fixed non-scrolling viewport layout:
- **Top Bar**: Back, media title, Undo/Redo, Quick Save Clip, Export.
- **Center**: Large video preview + playback controls + current timecode + collapsible Inspector (Trim, Audio, Crop, Overlays, Export).
- **Bottom**: Resizable timeline with adaptive time ruler, thumbnail strip, audio waveform, session markers, draggable selection handles, independent playhead, zoom controls, snap toggle.
