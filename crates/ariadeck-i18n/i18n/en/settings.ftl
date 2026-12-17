
settings-title = Application settings
settings-nav-general = General
settings-nav-profiles = Profiles
settings-nav-engine = Engine
settings-nav-network = Network
settings-nav-transfers = Transfers
settings-nav-notifications = Notifications
settings-nav-system = System
settings-nav-about = About
settings-nav-aria = Settings categories
settings-save = Save settings
settings-save-saving = Saving settings

settings-appearance = Appearance
settings-theme = Theme
settings-theme-system = System
settings-theme-light = Light
settings-theme-dark = Dark
settings-theme-aria = Color scheme

settings-language = Language
settings-language-description = Display language for AriaDeck. System follows the operating-system preference.
settings-language-aria = Display language

settings-categories = Categories
settings-categories-desc = Organize downloads by file type. Extensions match automatically; unmatched files use General. Directories belong to the active profile's engine environment—use host paths for remote aria2.
settings-categories-empty = No categories yet. Add folders and file extensions to auto-route downloads.
settings-category-add = Add category
settings-category-is-fallback = Fallback
settings-category-edit = Edit
settings-category-name = Name
settings-category-extensions = Extensions
settings-category-extensions-hint = No extensions (never auto-matched)
settings-category-directory = Download directory
settings-category-directory-browse-aria = Choose category download directory
settings-category-remove = Remove
settings-category-no-directory = No directory selected
notice-settings-categories = Download categories saved.

settings-speed-limits = Speed limits
settings-download-limit = Download limit
settings-upload-limit = Upload limit

settings-transfer-policy = Transfer policy
settings-max-concurrent = Max concurrent downloads
settings-connections-per-server = Connections per server
settings-split = Split
settings-min-split-size = Min split size
settings-file-allocation = File allocation
settings-file-allocation-desc = How aria2 reserves disk space for new downloads.
settings-file-allocation-aria = File allocation method
settings-file-allocation-none = None
settings-file-allocation-prealloc = Prealloc
settings-file-allocation-trunc = Trunc (truncate)
settings-file-allocation-falloc = Falloc (posix_fallocate)
settings-integrity-check = Integrity check
settings-integrity-check-desc = Verify checksums for new downloads by default when the engine supports it.
settings-integrity-check-enable = Enable integrity check for new downloads
settings-integrity-check-disable = Disable integrity check for new downloads
settings-transfer-policy-hint = Concurrent downloads: all current and future downloads. Connections/split/allocation/integrity: new downloads by default.

settings-tracker-list = BitTorrent trackers
settings-tracker-list-desc = Optional extra announce URLs applied as aria2 global bt-tracker. Network fetch happens only when you refresh or enable auto-refresh (using your configured download proxy and mirror rules).
settings-tracker-enabled = Apply extra trackers
settings-tracker-enabled-desc = Push the list below to aria2 as bt-tracker for new BitTorrent downloads.
settings-tracker-enabled-aria = Enable extra BitTorrent trackers
settings-tracker-source = List source
settings-tracker-source-desc = Curated public presets, custom HTTPS subscription URLs, or both merged together.
settings-tracker-source-aria = Tracker list source
settings-tracker-source-curated = Curated
settings-tracker-source-custom = Custom URLs
settings-tracker-source-both = Both
settings-tracker-presets = Curated presets
settings-tracker-presets-desc = Select one or more built-in public lists to merge and deduplicate on refresh.
settings-tracker-preset-ngosang-best = ngosang · best
settings-tracker-preset-ngosang-all = ngosang · all
settings-tracker-preset-ngosang-best-ip = ngosang · best_ip
settings-tracker-preset-xiu2-best = XIU2 · best
settings-tracker-preset-xiu2-all = XIU2 · all
settings-tracker-preset-xiu2-http = XIU2 · http
settings-tracker-custom-urls = Custom subscription URLs
settings-tracker-custom-urls-placeholder =
    https://example.com/trackers-1.txt
    https://example.com/trackers-2.txt
settings-tracker-custom-urls-hint = One HTTPS URL per line (up to 16). Refresh merges and deduplicates all sources.
settings-tracker-auto-refresh = Auto-refresh daily
settings-tracker-auto-refresh-desc = While AriaDeck is running, re-download the list at most once per day. Off by default.
settings-tracker-auto-refresh-aria = Automatically refresh tracker list daily
settings-tracker-refresh = Refresh now
settings-tracker-refresh-aria = Download tracker list from the selected source
settings-tracker-last-refreshed = { $count } trackers · last refresh { $when }
settings-tracker-never-refreshed = { $count } trackers · not refreshed yet
settings-tracker-time-just-now = just now
settings-tracker-time-minutes = { $count ->
    [one] 1 minute ago
   *[other] { $count } minutes ago
}
settings-tracker-time-hours = { $count ->
    [one] 1 hour ago
   *[other] { $count } hours ago
}
settings-tracker-time-days = { $count ->
    [one] 1 day ago
   *[other] { $count } days ago
}
settings-tracker-list-text = Tracker list
settings-tracker-format-dedupe = Format & dedupe
settings-tracker-format-dedupe-aria = Format and deduplicate tracker list
settings-tracker-clear = Clear
settings-tracker-clear-aria = Clear tracker list text
settings-tracker-list-placeholder =
    https://tracker.example/announce
    udp://tracker.example:80/announce
settings-tracker-list-hint = One announce URL per line (also accepts comma-separated paste). Refreshing replaces this list with the fetched result; Save applies changes to aria2 when enabled.
settings-tracker-list-diagnostics = { $duplicates } duplicate · { $invalid } invalid · { $truncated } over limit (ignored on apply).

settings-notifications = Notifications
settings-volume = Volume
settings-volume-aria = Notification volume
settings-volume-desc = Grouped completion and error surfaces stay in-app. Quiet keeps command feedback but hides automatic toasts; Silent suppresses all toasts.
settings-volume-normal = Normal
settings-volume-quiet = Quiet
settings-volume-silent = Silent
settings-notify-completion = On completion
settings-notify-completion-desc = Notify when a download completes.
settings-notify-error = On error
settings-notify-error-desc = Notify when a download fails.
settings-notify-engine = Engine events
settings-notify-engine-desc = Notify when the local engine restarts or fails.
settings-notify-os = OS notifications
settings-notify-os-desc = Also emit native desktop notifications for automatic events.
settings-notify-low-disk = Low disk space
settings-notify-low-disk-desc = Warn when free space on the download volume is low.

settings-window-tray = Window and tray
settings-tray-icon = System tray icon
settings-tray-icon-desc = Show AriaDeck in the system tray.
settings-start-minimized = Start minimized to tray
settings-start-minimized-desc = Launch AriaDeck minimized to the tray.
settings-close-behavior = When I close the window
settings-close-behavior-desc = Closing the window can hide AriaDeck to the tray while downloads continue.
settings-close-behavior-aria = Window close behavior
settings-close-minimize = Minimize to tray
settings-close-quit = Quit
settings-tray-hint = Tray menu: Show AriaDeck, Pause all, Resume all, Quit. Managed aria2 is owned by this process and stops on quit; remote profiles keep their engines running.

settings-power = Power management
settings-keep-awake = Prevent sleep while downloading
settings-keep-awake-desc = Keep the computer awake while downloads are active.
settings-action-after-done = When all downloads complete
settings-action-after-done-desc = Choose an action to perform after all active downloads finish.
settings-action-none = Do nothing
settings-action-sleep = Sleep
settings-action-hibernate = Hibernate
settings-action-shutdown = Shut down

settings-bridge = Browser bridge
settings-bridge-auto-submit = Add without confirming
settings-bridge-auto-submit-desc = Start downloads handed over by the browser extension immediately instead of filling the Add Download dialog. Every add still leaves a notice and an activity entry.
settings-bridge-cookies = Send cookies
settings-bridge-cookies-desc = Allow the extension to attach the site's cookie so downloads behind a login work. Off unless you need it.
settings-bridge-hint = Cookies are used for the download only: scoped to that site, kept in memory, never written to settings, history, logs, or a diagnostic export—and never restored after a restart, so a retried download may need signing in again. The extension must also grant the site permission. Requires the browser bridge to be enabled during installation.

settings-clipboard = Clipboard
settings-clipboard-watch = Watch clipboard for links
settings-clipboard-watch-desc = Monitor the clipboard while AriaDeck is running and open the Add Download dialog when a download or magnet link is copied (without starting downloads automatically).
settings-clipboard-watch-hint = Matches magnet, FTP/SFTP, and HTTP(S) links ending with common or category file extensions. Ordinary web page URLs and mixed text are ignored.

settings-network-proxy = Network proxy
settings-proxy-mode-aria = Download proxy mode
settings-proxy-disabled = Disabled
settings-proxy-system = System
settings-proxy-manual = Manual
settings-proxy-system-hint = Uses the operating-system or environment proxy (HTTP/HTTPS/FTP). Endpoints are normalized for aria2 (https:// proxy URLs become http:// so TLS is not opened against the proxy itself). PAC/auto-config scripts are not supported. Proxy passwords are not read from the OS—use Manual for authenticated proxies. Applied to downloads only, not the aria2 RPC connection.
settings-proxy-check-certificate = Verify HTTPS certificates
settings-proxy-check-certificate-desc = Maps to aria2 check-certificate. Leave on unless diagnosing TLS handshake failures through a local proxy or MITM CA.
settings-proxy-check-certificate-aria = Toggle HTTPS certificate verification
settings-proxy-all = All protocols
settings-proxy-http = HTTP
settings-proxy-https = HTTPS
settings-proxy-ftp = FTP
settings-proxy-bypass = Bypass hosts
settings-proxy-username = Username
settings-proxy-password = Password
settings-proxy-password-keep = Keep saved proxy password
settings-proxy-password-clear = Clear saved proxy password
settings-proxy-password-saved = A proxy password is saved in the system credential store.
settings-proxy-password-remove-hint = The saved proxy password will be removed.

settings-profiles = Profiles
settings-profile-env-scope = Per-profile engine environment
settings-profile-env-scope-desc = Categories (download directories), download proxy, speed limits, transfer policy, and tracker list are stored per profile and switch when you activate a different profile. Theme, language, notifications, and tray stay client-wide.
settings-profile-env-local-note = Local profiles: category directories are paths on this computer. AriaDeck creates them and can open folders for completed tasks.
settings-profile-env-remote-note = Remote profiles: category directories are paths on the aria2 host (not this PC). Use that machine's path style (for example /data/downloads). AriaDeck does not create remote folders or open them locally.
settings-profile-env-switch-hint = Activating or editing the active profile reloads its environment and reconnects the engine automatically.
settings-engine-cores = Managed aria2 cores
settings-language-saved = Language preference saved.
settings-profile-kind-local = Local
settings-profile-kind-remote = Remote
settings-profile-kind-aria = Profile kind
settings-profile-apply = Apply changes
settings-profile-apply-aria = Apply profile editor changes
settings-profile-cancel-aria = Cancel profile editor
settings-profile-add-local = Add local profile
settings-profile-add-local-aria = Add a local managed aria2 profile
settings-profile-add-remote = Add remote profile
settings-profile-add-remote-aria = Add a remote RPC aria2 profile
settings-profile-save = Save profiles
settings-profile-save-aria = Save the profile catalog
settings-profile-delete-cancel-aria = Cancel profile delete
settings-item-active = Active
settings-item-activate = Activate
settings-item-edit = Edit
settings-profile-active-aria = { $name } is active
settings-profile-activate-aria = Activate { $name }
settings-profile-edit-aria = Edit { $name }
settings-profile-delete-aria = Delete { $name }
settings-profile-editor-title = Edit profile ({ $id })
settings-profile-editor-hint = Apply changes saves the profile catalog to disk immediately.
settings-profile-executable-label = Executable (optional — empty uses managed core)
settings-profile-executable-browse-aria = Choose pinned aria2c executable
settings-profile-secret-clear = RPC secret (will clear on Apply)
settings-profile-secret-saved = RPC secret (saved; enter a new value to replace)
settings-profile-secret-optional = RPC secret (optional)
settings-profile-secret-keep = Keep saved secret
settings-profile-secret-remove = Clear saved secret
settings-profile-secret-none = No saved secret
settings-profile-secret-toggle-aria = Toggle clearing the saved RPC secret
settings-profile-delete-title = Delete profile "{ $name }"?
settings-profile-delete-active-hint = This is the active profile. Another profile will become active. Local session data is not deleted from disk.
settings-profile-delete-hint = Local session data is not deleted from disk. This saves the catalog immediately.
settings-profile-delete-confirm = Delete profile
settings-profile-delete-confirm-aria = Confirm delete { $name }
settings-profile-summary-local-managed = Local - uses managed core
settings-profile-summary-local-pinned = Local - pinned { $path }
settings-profile-no-endpoint = no endpoint
settings-profile-summary-remote = Remote - { $endpoint }
settings-profile-summary-remote-secret = Remote - { $endpoint } - secret saved
settings-core-browse-aria = Choose aria2c executable to import or link
settings-core-import = Import copy
settings-core-import-aria = Import a copy of the aria2c path into managed cores
settings-core-link = Link path
settings-core-link-aria = Register the aria2c path without copying
settings-core-rollback = Rollback
settings-core-rollback-aria = Activate the last working managed aria2 core
settings-core-verify = Verify
settings-core-remove = Remove
settings-core-empty = No managed cores yet. Import or link an aria2c executable below.
settings-core-none = none
settings-core-summary = { $count } installed - active { $active }
settings-core-version-label = aria2 { $version }
settings-core-source-imported = Imported
settings-core-source-linked = Linked
settings-core-source-managed = Managed
settings-core-status-ready = Ready
settings-core-status-missing-executable = Missing executable
settings-core-status-missing-manifest = Missing manifest
settings-core-last-working = last working
settings-core-executable-missing = executable missing
settings-core-active-aria = aria2 { $version } is active
settings-core-activate-aria = Activate aria2 { $version }
settings-core-verify-aria = Verify aria2 { $version }
settings-core-remove-aria = Remove aria2 { $version }
settings-pick-download-directory = Choose download directory
settings-pick-aria2c = Choose aria2c
settings-pick-aria2c-windows = Choose aria2c.exe

settings-about-app = Application
settings-about-name = Name
settings-about-version = Version
settings-about-authors = Authors
settings-about-description = Description
settings-about-description-value = A native desktop client for aria2.
settings-about-runtime = Runtime
settings-about-platform = Platform
settings-about-aria2-version = Connected aria2
settings-about-aria2-unknown = Not available
settings-update-title = Application updates
settings-update-status = Update status
settings-update-disabled = Updates are available only in official desktop release builds.
settings-update-check = Check now
settings-update-checking = Checking for updates…
settings-update-current = AriaDeck is up to date.
settings-update-available = Version { $version } is available.
settings-update-downloading = Downloading and verifying the update package…
settings-update-download-progress = Downloading update: { $downloaded } / { $total } ({ $percent }%)
settings-update-downloaded = Update verified. Confirm to install and restart.
settings-update-failed = Update check or download failed.
settings-update-open-release = Open release page
settings-update-download-install = Download update
settings-update-install = Install and restart
settings-transfer-title = Settings backup
settings-export = Export settings
settings-export-description = Saves a portable JSON document without passwords or keychain credential references.
settings-export-aria = Export settings without credentials
settings-import = Import settings
settings-import-description = Validates and applies an AriaDeck settings export. Passwords stored on this device remain local and unchanged.
settings-import-aria = Import settings from JSON
settings-import-picker-prompt = Choose AriaDeck settings
settings-diagnostics-title = Support diagnostics
settings-diagnostics-export = Export redacted diagnostics
settings-diagnostics-description = Saves a ZIP with runtime versions, connection state, profile type, and aggregate counts. Download URLs, paths, settings, credentials, and logs are excluded.
settings-diagnostics-export-aria = Export a redacted diagnostic ZIP

# B4 — shared Get-aria2 panel (Settings > Engine and the first-run guide)
core-setup-section = Get aria2
core-setup-found-title = Found on this machine
core-setup-rescan = Rescan
core-setup-rescan-aria = Scan this machine for aria2 again
core-setup-scanning = Scanning this machine for aria2…
core-setup-not-scanned = Not scanned yet.
core-setup-none-found = No aria2 found on this machine.
core-setup-found-summary = { $count } found
core-setup-already-registered = already managed
core-setup-import-aria = Import a copy of { $path } into managed cores
core-setup-link-aria = Register { $path } without copying
core-origin-environment = ARIADECK_ARIA2C_PATH
core-origin-path = On PATH
core-origin-scoop = Scoop
core-origin-winget = WinGet
core-origin-chocolatey = Chocolatey
core-origin-homebrew = Homebrew
core-origin-system = System install
core-origin-portable = Next to AriaDeck
core-setup-download-title = Download aria2
core-setup-download-description = aria2 { $version } for { $target }
core-setup-download-verified = The SHA-256 checksum is pinned in this build and verified before install.
core-setup-download-consent = Nothing is downloaded until you choose Download.
core-setup-download-emulated = No native build exists for this CPU; the 64-bit build runs under Windows emulation.
core-setup-download-unavailable = No verified aria2 download is published for this platform. Install aria2 with your package manager, then use Browse below.
core-setup-download-action = Download
core-setup-download-running = Downloading…
core-setup-download-aria = Download and verify aria2 { $version }
core-setup-manual-title = Choose manually
core-setup-manual-description = Import copies the executable into AriaDeck's managed cores; Link registers the path where it is.

# Input placeholders
settings-profile-name-placeholder = Local aria2
settings-profile-executable-placeholder = Leave empty to use the active managed core
settings-profile-secret-placeholder = Leave blank to keep the saved secret
settings-proxy-username-placeholder = Optional username
settings-proxy-password-placeholder = Optional password or replacement
settings-category-name-placeholder = General

# Platform capability hints
settings-keep-awake-unsupported-desc = Keep-awake power management is currently supported on Windows only.
settings-bridge-unsupported-desc = Native browser bridge packaging and registration are currently supported on Windows only.

# Network — Domain Header Presets & URL Mirror Rules
settings-network-header-presets = Domain header presets
settings-header-presets-desc = Auto-fill Referer, User-Agent, and custom headers when a download URL matches these host patterns. Cookies and Authorization headers are excluded.
settings-header-presets-empty = No domain header presets configured.
settings-header-preset-add = Add preset
settings-header-preset-name = Preset name
settings-header-preset-name-placeholder = e.g. CDN Referer
settings-header-preset-domains = Matching hosts (comma-separated, e.g. *.example.com)
settings-header-preset-no-domains = No host patterns configured
settings-network-mirrors = Mirror rewrite rules & pre-add probe
settings-auto-probe-on-add = Auto-probe single HTTP(S) URLs in Add Download
settings-auto-probe-on-add-desc = Automatically run a lightweight HEAD/Range request after typing a link to resolve filename and size.
settings-mirror-keep-original = Keep original URL as fallback mirror
settings-mirror-keep-original-desc = When enabled, aria2 receives both the rewritten mirror and the original source URL.
settings-mirror-templates = Quick-add templates:
settings-mirror-rules-empty = No mirror rewrite rules configured.
settings-mirror-rule-add = Add mirror rule
settings-mirror-rule-match-kind = Match mode
settings-mirror-kind-prefix = Prefix
settings-mirror-kind-host = Host
settings-mirror-rule-name = Rule name
settings-mirror-rule-name-placeholder = e.g. GitHub Release Mirror
settings-mirror-rule-pattern = Match pattern
settings-mirror-rule-replacement = Mirror replacement

# Settings search & anchor navigation
settings-search-placeholder = Search settings…
settings-search-aria = Search settings across all categories
settings-search-clear = Clear settings search
settings-search-empty = No matching settings found.
settings-anchors-title = On this page
settings-anchors-aria = Jump to section on this page
settings-anchors-hide = Hide page navigation
settings-anchors-show = Show page navigation
