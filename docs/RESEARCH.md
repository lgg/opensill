# Research backlog and initial findings

| Reference | Study/adapt |
|---|---|
| [WindowSill extensions](https://github.com/WindowSill-app/Extensions) | Full extension inventory, context triggers, clipboard helpers, media/calls; verify each file license |
| [WindowSill issue #63](https://github.com/WindowSill-app/ProjectManagement/issues/63) | Mixed-monitor layout regression and onboarding clipping; acceptance tests |
| [Orbital](https://github.com/CrowKing63/Orbital) | Selection actions |
| [WritingTools](https://github.com/theJayTea/WritingTools) | AI providers and prompts |
| [Seelen UI](https://github.com/eythaann/Seelen-UI) | Rust/Tauri panels, display handling and appearance |
| [Zebar](https://github.com/glzr-io/zebar), [YASB](https://github.com/amnweb/yasb), [GlazeWM](https://github.com/glzr-io/glazewm) | Widgets, multi-display and window integration |
| [Flow Launcher](https://github.com/Flow-Launcher/Flow.Launcher), [plugin registry](https://github.com/Flow-Launcher/Flow.Launcher.PluginsManifest) | SDK and discovery |
| [PowerToys](https://github.com/microsoft/PowerToys) | Windows APIs and extensibility |
| [PasteBar](https://github.com/PasteBar/PasteBarApp), [CopyQ](https://github.com/hluk/CopyQ), [Ditto](https://github.com/sabrogden/Ditto) | Clipboard design and failure cases |
| [Ollama](https://github.com/ollama/ollama), [llama.cpp](https://github.com/ggml-org/llama.cpp) | External endpoint protocols only |

Initial verification: [PasteBar #323](https://github.com/PasteBar/PasteBarApp/issues/323) reports long clipboard locks and CLIPBRD_E_CANT_OPEN in other apps. [CopyQ #3125](https://github.com/hluk/CopyQ/issues/3125) reports a Wayland freeze and a Windows delay in discussion. Neither demonstrates universal behavior; neither is assumed optimal. Prefer our own event-driven, lock-minimal Windows engine; inspect implementations before borrowing design. [Win32 clipboard documentation](https://learn.microsoft.com/en-us/windows/win32/dataxchg/using-the-clipboard), [WinRT Clipboard](https://learn.microsoft.com/en-us/uwp/api/windows.applicationmodel.datatransfer.clipboard), [Tauri WebView versions](https://v2.tauri.app/reference/webview-versions/).

Do not copy incompatible GPL/AGPL code into a noncommercial/source-available project. Review upstream license and attribution for every imported file. Research backlog is not a claim of full source audit.
