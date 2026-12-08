# OpenSill glass-inspired design

References: [Apple Materials](https://developer.apple.com/design/human-interface-guidelines/materials), [frontend-design](https://github.com/anthropics/skills/tree/main/skills/frontend-design), [Flow Launcher](https://www.flowlauncher.com/), [YASB](https://github.com/amnweb/yasb), [Zebar](https://github.com/glzr-io/zebar), [Windows AppBar](https://learn.microsoft.com/en-us/windows/win32/shell/application-desktop-toolbars).

Five ranked native-approved actions by default, More for secondary actions, Tools for widgets and controls. Horizontal panel has bounded rows and no vertical scrolling; horizontal overflow has a subtle thumb. Vertical dock scrolls only when necessary. Fresh profiles reserve work area; saved explicit overlay/auto-hide preferences remain. Glass-inspired CSS is not Apple Liquid Glass or guaranteed OS compositor blur. Verify actual Windows WebView2 layout at 64/92/320 logical pixels, mixed DPI, all edges, light/dark, keyboard navigation, context changes and reserved work area. No new external dependencies.

Active playback and supported call actions are suggested in the normal rail (up to two widgets); idle desktop/history/pinned/countdown suggestions are selected only from the user's enabled widgets. All remaining widgets stay reachable under Tools. Action iconography is local CSS SVG masks, not remote fonts or libraries.

At 1250 logical pixels and above, the default dock has a three-zone single-row layout (context / centered actions / navigation) with a small status row. Smaller windows adapt to a two-row layout, with styled horizontal overflow only when necessary. Explicitly selected vertical docks retain controlled vertical scrolling.
