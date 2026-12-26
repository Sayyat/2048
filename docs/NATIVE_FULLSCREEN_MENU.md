# Fullscreen in the native window menu

The permanent in-game fullscreen control is removed. Windows users can open the native system menu by clicking the titlebar's top-left game icon, right-clicking its titlebar or pressing Alt+Space, then choose Fullscreen (F11). F11 / Alt+Enter still toggle borderless fullscreen; Esc returns to the original window. Native minimize, maximize and close controls are retained.

A fourth visible native caption button would require custom frame handling. The standard system menu is extensible through GetSystemMenu / InsertMenuW / WM_SYSCOMMAND, so this implementation keeps Windows' frame intact and places the command in that menu instead.

The Windows-only adapter installs one main-thread window subclass on the retained Bevy HWND. Its callback only records a toggle request; the Bevy update system applies the existing display toggle without touching Game. Native messages pass through DefSubclassProc and the subclass is removed on WM_NCDESTROY. The menu checkmark tracks fullscreen. F11 remains available if the menu hook cannot install. No permanent UI control or new external dependency is needed beyond the already-locked raw-window-handle crate.

Alt+Space is reserved for the native menu even when Alt is released in the same input update; regression cases check paused and running bot states and focused-button activation. 35 desktop release tests, Clippy with warnings denied and formatting pass. Native isolated testing opened the menu via Alt+Space and the titlebar icon, selected Fullscreen with the mouse and returned via Esc; game and clock remained unchanged.

Sources: [GetSystemMenu](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getsystemmenu), [WM_SYSCOMMAND](https://learn.microsoft.com/en-us/windows/win32/menurc/wm-syscommand), [Custom window frame](https://learn.microsoft.com/en-us/windows/win32/dwm/customframe).

Final-build native checks passed again after released-key handling was added. Both desktop executables were updated to SHA-256 C0969C6A23C8618BB6A667B574DD4B8C950DE09A75C1FB7AE4E2E01F72DC30D9. Existing actual user app instances were left running and the user save hash was unchanged during installation. [Results](native-fullscreen-results.json).
