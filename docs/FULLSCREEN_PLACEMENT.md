# Fullscreen control placement

The in-game fullscreen toggle moved out of the score row into a compact 36x32 control at the viewport top-right (6 px down, 52 px from the right, in design units). In the default window it is directly beneath the native maximize control. Both controls remain close in a maximized window. The app control remains visible in borderless fullscreen.

Only layout.rs changed. The existing display observer, F11/Alt+Enter/Esc behavior, glyph updates and native window controls retain their behavior. Clippy with warnings denied, formatting and the release build pass. Native isolated checks verified mouse enter/exit fullscreen, nearby placement, native maximize with its titlebar retained, and no header overlap. No new tests were added or repeated for this layout-only change.

Both desktop executables were updated to SHA-256 405970D064480E4E89263F787209DA8B0D805EDAD182F2C58F1C12A16EC97ED9. Existing user processes were left running and the actual user save hash was identical before and after installation. See [results](fullscreen-placement-results.json).
