# Common actions
common-yes = Yes
common-no = No
common-cancel = Cancel
common-close = Close
common-delete = Delete
common-rename = Rename

# Ribbon modes
mode-songs = Song Management
mode-session = Playlist
mode-live = Live / Stage Mode

# Ribbon bar & groups
ribbon-tooltip-save = Save
ribbon-tooltip-undo = Undo
ribbon-tooltip-redo = Redo
ribbon-tooltip-dark-mode = Dark mode
ribbon-tooltip-language = Language
ribbon-group-library = Library
ribbon-group-edit = Edit
ribbon-group-song = Song
ribbon-group-session = Session
ribbon-group-setlist = Setlist
ribbon-group-export = Export
ribbon-group-output = Output
ribbon-group-navigation = Navigation
ribbon-group-stage = Stage

# Ribbon commands
cmd-new-song = New Song
cmd-open = Open
cmd-save = Save
cmd-save-as = Save As
cmd-import = Import
cmd-export = Export
cmd-import-songbookpro = SongbookPro v1
cmd-undo = Undo
cmd-redo = Redo
cmd-delete = Delete
cmd-properties = Properties
cmd-arrangement-editor = Arrangement Editor
cmd-classic-editor = Classic Editor
cmd-transpose = Transpose
cmd-capo = Capo
cmd-print = Print
cmd-new-set = New Set
cmd-add-song = Add Song
cmd-remove = Remove
cmd-reorder = Reorder
cmd-package = Package
cmd-pdf = PDF
cmd-report = Report
cmd-start = Start
cmd-projector = Projector
cmd-blackout = Blackout
cmd-previous = Previous
cmd-next = Next
cmd-clear = Clear
cmd-preview = Preview
cmd-countdown = Countdown
cmd-alert = Alert

# Sidebar
sidebar-title = Songs
sidebar-view-all-songs = All Songs
sidebar-view-categories = Folders / Categories
sidebar-view-tags-key = Tags / Key
sidebar-search-hint = Search songs...
sidebar-all-categories = All Categories
sidebar-edit-categories-tooltip = Edit categories
sidebar-empty-library = No songs found in the configured library.
sidebar-open-library-folder = Open library folder
sidebar-no-matches = No matching songs.

# Song editor
song-title = Title
song-key = Key
song-credits = Credits
song-artist = Artist
song-editor-title = ChordPro Editor
song-auto-detect-sections = Auto-Detect Sections
song-select-text-first = Select text first
song-create-section = Create Section
song-custom-label = Custom label
song-create-custom = Create custom
song-credit-role = Role
song-credit-name = Name
song-credit-delete-tooltip = Delete credit
song-credit-language-tooltip = Language
song-credit-add = Add credit

# Arrangement editor
arrangement-title = Arrangement
arrangement-toolkit-title = Song components
arrangement-available-components = Available components
arrangement-drag-tooltip = Drag component
arrangement-lock-tooltip = Lock / unlock this component
arrangement-copy-chords-from = Copy chords from:
arrangement-remove-tooltip = Remove component
arrangement-label = Label
arrangement-syllables-tooltip = Approximate syllable count
arrangement-add-component = Add component

# Properties panel
properties-title = Song Properties
properties-section-musical = Musical
properties-section-classification = Classification
properties-section-language = Language
properties-section-copyright = Copyright & Rights
properties-section-references = References
properties-section-links = Links & Media
properties-section-custom-fields = Custom Fields
properties-section-file-info = File Info
properties-bpm = BPM
properties-time-signature = Time signature
properties-duration = Duration
properties-original-key = Original key
properties-last-played-key = Last played key
properties-capo = Capo
properties-feel = Feel
properties-vocal-range = Vocal range
properties-categories = Categories
properties-new-category-hint = New category
properties-add-category-tooltip = Add category
properties-category-suggestions = Category suggestions
properties-genres = Genres
properties-new-genre-hint = New genre
properties-add-genre-tooltip = Add genre
properties-genre-suggestions = Genre suggestions
properties-year = Year
properties-tags = Tags
properties-add-tag = Add tag
properties-default-language = Default language
properties-language-layers = Language layers: { $count }
properties-copyright = Copyright
properties-legal-references = Legal References
properties-legal-reference-item = Legal Reference { $index }
properties-legal-scheme = Scheme
properties-value = Value
properties-add-legal-reference = Add legal reference
properties-references = References
properties-external-references = External References
properties-reference-item = Reference { $index }
properties-source = Source
properties-add-reference = Add reference
properties-link-item = Link { $index }
properties-link-type = Type
properties-link-label = Label
properties-link-uri = URI
properties-add-link = Add link
properties-add-custom-field = Add custom field
properties-schema-version = Schema version: { $version }
properties-song-id = Song ID: { $id }
properties-slug = Slug
properties-created = Created: { $timestamp }
properties-updated = Updated: { $timestamp }

# Session & Live views
session-title = Session / Set Management
session-subtitle = Build a setlist and prepare songs for a service or rehearsal.
session-sample-title = Sunday Service
session-sample-meta = 4 songs · 28 minutes
live-title = Live / Stage Mode
live-subtitle = Control the active setlist and live projection.
live-setlist = Setlist
live-slide = Live Slide
live-preview = Preview
live-projector-offline = Projector: Not connected
live-stage-offline = Stage display: Offline

# Status bar
status-unsaved-changes = { $status } • Unsaved changes
status-zoom = Zoom 100%
status-format = Format: ChordPro
status-bpm = BPM: 84
status-key = Key: C

# Dialogs
dialog-delete-song-title = Delete song?
dialog-delete-song-body = Really delete this song?

dialog-delete-component-title = Delete component?
dialog-delete-component-body = This component is used in the arrangement. If you delete it, all instances in the arrangement will be removed, too. Are you sure you want this?

dialog-ai-format-title = Music AI Format Detected
dialog-ai-format-body = This format looks like a music AI-typical format like Suno, Udio, etc. — is this correct?
dialog-ai-format-detected-tags = Detected tags: { $tags }
dialog-ai-format-chords-note = Chords like [C], [Am7], or [C] [G] are always preserved as chords.
dialog-ai-format-yes = Yes, convert AI tags
dialog-ai-format-no = No, standard ChordPro

dialog-category-manager-title = Edit Categories
dialog-category-new-hint = New category...
dialog-category-empty = No categories yet.
dialog-category-usage-tooltip = { $count ->
    [one] Used in 1 song
   *[other] Used in { $count } songs
}
dialog-category-delete-tooltip = Delete category
dialog-category-rename-title = Rename category?
dialog-category-delete-title = Delete category?
dialog-category-confirm-body = { $count ->
    [one] This action will affect 1 song and save all files. Continue?
   *[other] This action will affect { $count } songs and save all files. Continue?
}

# File dialogs
file-dialog-open-library = Open Song Library
file-dialog-open-song = Open ProjectorCraft Song
file-dialog-save-song = Save ProjectorCraft Song
file-dialog-song-filter = ProjectorCraft Song
file-dialog-import-songbookpro = Import SongbookPro v1
file-dialog-songbookpro-filter = SongbookPro

# Status messages
status-ready = Ready
status-view-selected = { $view } view selected
status-command-selected = { $command } selected
status-properties-shown = Song properties shown
status-properties-hidden = Song properties hidden
status-settings-save-error = Could not save settings: { $error }
status-classic-editor-activated = Classic editor activated
status-arrangement-editor-activated = Arrangement editor activated
status-auto-detected-sections = { $count ->
    [one] Auto-detected 1 section
   *[other] Auto-detected { $count } sections
}
status-auto-detect-cancelled = Auto-detect cancelled
status-created-section = Created section { $label }
status-new-song-created = New song created
status-library-selection-cancelled = Library folder selection cancelled
status-library-empty = No songs found in the configured library
status-library-loaded = { $count ->
    [one] Loaded 1 song from library
   *[other] Loaded { $count } songs from library
}
status-unsaved-before-load = Unsaved changes were not saved; { $status }
status-category-exists = Category '{ $name }' already exists
status-category-added = Added category '{ $name }'
status-category-cancelled = Category change cancelled
status-category-rename-error = Could not update songs for renamed category: { $error }
status-category-renamed-songs = { $count ->
    [one] Renamed category '{ $old }' to '{ $new }' in 1 song
   *[other] Renamed category '{ $old }' to '{ $new }' in { $count } songs
}
status-category-renamed = Renamed category '{ $old }' to '{ $new }'
status-category-delete-error = Could not update songs for deleted category: { $error }
status-category-deleted-songs = { $count ->
    [one] Deleted category '{ $name }' from 1 song
   *[other] Deleted category '{ $name }' from { $count } songs
}
status-category-deleted = Deleted category '{ $name }'
status-category-catalog-save-error = Could not save category catalog: { $error }
status-genre-catalog-save-error = Could not save genre catalog: { $error }
status-open-cancelled = Open cancelled
status-no-song-to-delete = No opened song to delete
status-song-deleted = Deleted { $path }
status-song-delete-error = Could not delete song: { $error }
status-song-delete-cancelled = Song deletion cancelled
status-component-deleted = Component deleted
status-component-delete-cancelled = Component deletion cancelled
status-copied-chords = Copied chords from { $label }
status-songbookpro-cancelled = SongbookPro import cancelled
status-configure-library-before-import = Configure a song library folder before importing
status-songbookpro-import-error = Could not import SongbookPro: { $error }
status-songs-folder-error = Could not create songs folder: { $error }
status-imported-filename-error = Could not create imported song file name
status-imported-write-error = Could not write imported song { $path }: { $error }
status-imported-serialize-error = Could not serialize imported song: { $error }
status-songbookpro-imported = { $count ->
    [one] Imported 1 SongbookPro song
   *[other] Imported { $count } SongbookPro songs
}
status-unsupported-schema = Unsupported schema version { $version }
status-parse-song-error = Could not parse song: { $error }
status-read-song-error = Could not read song: { $error }
status-opened-song = Opened { $path }
status-save-cancelled = Save cancelled
status-export-cancelled = Export cancelled
status-export-success = Exported song to { $path }
status-export-copied = Copied exported song text to clipboard.
status-export-error = Export failed: { $error }
song-untitled = Untitled Song
status-save-no-library = Could not save: configure a song library folder first
status-serialize-song-error = Could not serialize song: { $error }
status-saved-song = Saved { $path }
status-save-song-error = Could not save song: { $error }
status-language-changed = Language changed to { $language }

# Settings mode & ribbon
mode-settings = Settings
ribbon-group-language = Language
ribbon-group-theming = Theming
ribbon-group-display-setup = Display Setup
cmd-settings-language = Language
cmd-settings-spellcheck = Spellcheck
cmd-settings-app-theme = App Theme
cmd-settings-presentation-colors = Presentation
cmd-settings-displays = Displays
cmd-settings-add-screen = Add Screen

# Settings view
settings-title = Settings
settings-subtitle = Configure application language, visual appearance, and output displays.
settings-coming-soon = Prepared for a future release (no function yet)

settings-language-title = Language & Spellcheck
settings-language-app-label = Application language
settings-language-app-hint = Switches the entire user interface immediately.
settings-spellcheck-label = Spellcheck languages
settings-spellcheck-hint = Configure active dictionaries for lyrics editing.
settings-spellcheck-placeholder = Not configured yet (coming soon)

settings-theming-title = Theming & Presentation Colors
settings-theming-app-group = Application Appearance
settings-theming-mode-label = Color mode
settings-theming-mode-light = Light
settings-theming-mode-dark = Dark
settings-theming-tint-label = Application tint / accent
settings-theming-tint-placeholder = Custom tint presets coming soon
settings-theming-presentation-group = Presentation Colors
settings-theming-presentation-hint = Preview of future slide and stage color configuration.
settings-theming-pres-bg = Background
settings-theming-pres-lyrics = Lyrics text
settings-theming-pres-chords = Chords
settings-theming-pres-accent = Highlight / Active line

settings-display-title = Display Setup
settings-display-hint = Manage output devices alongside the permanent control screen. Output assignment will follow in a later release.
settings-display-role-control = Control Screen
settings-display-role-musician = Musician Screen
settings-display-role-teleprompter = Teleprompter
settings-display-role-stream = Stream Screen
settings-display-role-audience = Audience Screen
settings-display-primary-badge = Primary · Permanent
settings-display-output-placeholder = Output device: Not assigned yet
settings-display-add-button = Add screen
settings-display-remove-tooltip = Remove screen

status-display-added = Added display '{ $name }'
status-display-removed = Removed display '{ $name }'

# Song view modes & Chords-over-Lyrics
ribbon-group-view = View
cmd-song-view = Song View
cmd-chordpro-editor = ChordPro Editor
song-view-empty = No lyrics or chords yet. Switch to the ChordPro Editor to add content.
song-view-untitled = Untitled Song
status-song-view-activated = Song view activated

# Active theming, per-display styles & multilingual songs
settings-theming-reset = Reset
settings-theming-lyrics-size = Lyrics font size
settings-theming-chords-size = Chords font size
settings-display-appearance-header = Appearance & Font
settings-display-inherit-default = Use default presentation style
settings-display-layout-label = Layout mode
settings-display-layout-full-page = Full page
settings-display-layout-multi-line = Multi-line / Slide

song-language-switcher-tooltip = Song language
song-language-default-tag = Default
song-language-set-default = Set as default language
song-language-add = Add language...
song-language-search-hint = Filter languages...

properties-active-language = Active language: { $language }
properties-subtitle = Subtitle
properties-notes = Notes
properties-alt-titles = Alternative titles
properties-add-alt-title = Add alternative title
properties-language-copyright = Copyright ({ $language })

status-song-language-switched = Switched song language to { $language }
status-song-language-added = Added song language { $language }
status-song-default-language-set = Default song language set to { $language }

# Song language overwrite & sidebar language filter
song-language-change-current = Change language of this version...
properties-active-language-label = Active language
sidebar-all-languages = All Languages
sidebar-languages-selected = Languages: { $languages }
sidebar-language-filter-reset = Reset filter
sidebar-language-filter-empty = No languages in library
status-song-language-changed = Changed song language from { $old } to { $new }
status-song-language-exists = Language { $language } already exists in this song

# Preferred / favorite languages
settings-preferred-languages-label = Preferred languages
settings-preferred-languages-hint = Pinned at the top of language dropdowns for quick access.
settings-preferred-languages-add = Add preferred language
settings-preferred-languages-empty = No preferred languages configured yet.


# File Backstage & Navigation
ribbon-tab-file = File
backstage-back-tooltip = Back to workspace
backstage-tab-start = Start
backstage-tab-new = New
backstage-tab-open = Open
backstage-tab-options = Options
backstage-tab-info = Info
backstage-tab-quit = Quit

# Backstage Start & Recent Libraries
backstage-start-greeting = Welcome
backstage-start-subtitle = Open an existing song library or create a new one to get started.
backstage-start-card-new-title = New Library
backstage-start-card-new-desc = Create a fresh library folder with metadata scaffolding.
backstage-start-card-open-title = Open Library
backstage-start-card-open-desc = Choose an existing song library directory.
backstage-start-card-continue-title = Continue: { $name }
backstage-start-card-continue-desc = { $count ->
    [one] Return to workspace (1 song)
   *[other] Return to workspace ({ $count } songs)
}
backstage-recent-pill = Recently used
backstage-recent-col-name = Name
backstage-recent-col-opened = Last opened
backstage-recent-empty = No libraries opened yet. Create a new library or open an existing folder.
backstage-recent-unavailable = Folder not found
backstage-recent-remove-tooltip = Remove from recent list
backstage-recent-active-badge = Open

# Backstage New Library
backstage-new-title = Create New Library
backstage-new-subtitle = Choose an existing folder and enter a name to create the new library directory and metadata structure.
backstage-new-parent-label = Parent directory
backstage-new-parent-placeholder = No directory selected yet...
backstage-new-browse-button = Choose folder...
backstage-new-name-label = Library name
backstage-new-name-hint = e.g. Church Songbook
backstage-new-preview-label = Target folder
backstage-new-scaffold-hint = Creates folders songs/, setlists/, meta/ and metadata files (library.json, categories.json, genres.json).
backstage-new-create-button = Create Library
backstage-new-error-no-parent = Please choose a parent directory first.
backstage-new-error-empty-name = Please enter a library name.
backstage-new-error-invalid-name = The name '{ $name }' contains invalid folder characters.
backstage-new-error-parent-missing = Parent directory does not exist: { $path }
backstage-new-error-already-exists = A folder already exists at { $path }.
backstage-new-error-io = Could not create library: { $error }
file-dialog-select-library-parent = Select Parent Directory for New Library
status-library-created = Created and opened library '{ $name }'
status-library-not-found = Library folder is currently unavailable: { $path }

# Backstage Open
backstage-open-title = Open
backstage-open-subtitle = Open a song library folder or load an individual song file.
backstage-open-library-button = Open library folder...
backstage-open-song-button = Open single song...

# Backstage Import
backstage-import-title = Import
backstage-export-title = Export
backstage-export-subtitle = Export the currently open song to an external format or as a printable PDF lead sheet.
backstage-export-song-label = Current song
backstage-export-formats-heading = Export Format
backstage-export-run-button = Export…
backstage-export-copy-button = Copy to Clipboard
backstage-export-no-plugins = No export plugins are currently enabled. Enable the formats you need on demand under Options → Plugins.
backstage-export-pdf-font-label = Font style:
backstage-export-pdf-font-proportional = Proportional (Sans-Serif)
backstage-export-pdf-font-monospace = Monospace (Courier)
backstage-export-pdf-show-chords = Include chords
backstage-import-subtitle = Choose an import format to add songs into the currently open library.
backstage-import-no-library = Please create a library or open an existing one first.
backstage-import-target-library = Target library: { $name } ({ $path })
backstage-import-formats-heading = Import format
backstage-import-coming-soon = Coming soon
backstage-import-extensions-label = Supported extensions
backstage-import-run-button = Import...
backstage-import-format-unavailable = This import format is not available yet.
import-format-songbookpro-name = SongbookPro v1
import-format-songbookpro-desc = Import songs and chords from SongbookPro archives (.sync, .sbpbackup) or single song files (.json).
import-format-chordpro-name = ChordPro
import-format-chordpro-desc = Import standard ChordPro text files.
import-format-openlyrics-name = OpenLyrics XML
import-format-openlyrics-desc = Import OpenLyrics XML song files.
import-format-songbeamer-name = SongBeamer
import-format-songbeamer-desc = Import SongBeamer (.sng) song files.

# Backstage Options Sub-Pages
settings-search-hint = Search
settings-search-no-matches = No matching sections.
settings-nav-general = General
settings-nav-language = Language
settings-nav-appearance = Appearance & Colors
settings-nav-displays = Display Setup
settings-general-startup-group = Startup
settings-general-show-start-screen = Show Start screen when ProjectorCraft launches
settings-general-show-start-screen-hint = On: opens File > Start with your recent libraries. Off: opens directly in the workspace.
settings-general-recent-group = Recent Libraries
settings-general-recent-count = { $count ->
    [one] 1 recent library saved in history.
   *[other] { $count } recent libraries saved in history.
}
settings-general-clear-recent = Clear recent list

# Backstage Info
backstage-info-title = About ProjectorCraft
backstage-info-tagline = Native, offline-first songbook management and live stage projection.
backstage-info-version-label = Version
backstage-info-license-label = License
backstage-info-license-value = GNU General Public License v3.0 or later (GPL-3.0-or-later)
backstage-info-github-label = GitHub
backstage-info-library-label = Active library
backstage-info-no-library = No library open
backstage-info-song-count = { $count ->
    [one] 1 song
   *[other] { $count } songs
}
backstage-info-privacy = Offline-first: zero telemetry, no accounts, and no unsolicited network connections.


# Import deduplication & conflict resolution
import-diff-title = Title
import-diff-subtitle = Subtitle
import-diff-lyrics = Lyrics / Chords
import-diff-musical = Musical info
import-diff-metadata = Metadata
import-diff-language = Language
import-diff-custom-fields = Custom fields
dialog-import-conflict-title = Import Conflict ({ $current } of { $total })
dialog-import-conflict-body = The song '{ $title }' already exists in the library with different content. Do you want to overwrite the existing song or create a new song?
dialog-import-conflict-incoming-title = Imported title: { $title }
dialog-import-conflict-ref = External reference: { $source } = { $value }
dialog-import-conflict-changes = Changed areas: { $fields }
dialog-import-conflict-overwrite = Overwrite existing song
dialog-import-conflict-create-new = Create new song
dialog-import-conflict-skip = Skip
dialog-import-conflict-overwrite-all = Overwrite all
dialog-import-conflict-create-new-all = Create all as new
dialog-import-conflict-skip-all = Skip all
status-import-summary = Import finished: { $imported } new, { $overwritten } overwritten, { $skipped } skipped


# Live Server & Multi-Display Configuration
settings-server-title = Live Web Server & Network Displays
settings-server-hint = Embedded HTTP/WebSocket server for browser displays (Audience, Musician, Teleprompter, Stream). Stored locally in settings.json.
settings-server-status-running = Running on { $addr }
settings-server-status-stopped = Stopped
settings-server-start = Start server
settings-server-stop = Stop server
settings-server-restart = Restart
settings-server-restart-hint = Settings changed — restart the server to apply the new network configuration.
settings-server-bind-host-label = Bind Host / IP
settings-server-bind-host-hint = Bind to all interfaces (0.0.0.0, ::) or a specific local LAN IP address.
settings-server-port-label = Port (1–65535)
settings-server-public-host-label = Public / Display Hostname (optional)
settings-server-public-host-hint = Used in generated client URLs when Bind Host is 0.0.0.0 or ::.
settings-server-pin-label = Musician PIN (optional)
settings-server-pin-hint = Protects /musician and /api/*; /audience stays open without login.
settings-server-error-invalid-port = Please enter a valid port between 1 and 65535.
settings-server-urls-heading = Client URLs
settings-server-copy-url = Copy
settings-server-stream-transparent = Stream (OBS transparent)

# Live Cockpit, Teleprompter, Queue & Beamer
live-open-server-settings = Server Settings...
live-beamer-open = Open Beamer Window
live-beamer-close = Close Beamer Window
live-push-current-song = Send active editor song live
live-no-active-song = Select a song to display live slides.
live-queue-title = Musician Queue Proposals
live-queue-empty = No song suggestions from musicians yet.
live-queue-accept = Load live
live-queue-dismiss = Dismiss
live-overlay-title = Stage Overlay
live-overlay-none = None
live-overlay-clock = Clock
live-overlay-countdown = Min. Countdown
live-overlay-info-hint = Info text...
live-overlay-info-send = Show
live-overlay-bible-hint = Verse text...
live-overlay-bible-send = Show
live-prompter-title = Teleprompter Channel
live-prompter-hint = Exclusive Regie-to-Prompter cue. Never shown on Audience or Beamer.
live-prompter-input-hint = Message for teleprompter...
live-prompter-send = Send cue
live-prompter-clear = Clear
live-prompter-active = Active cue: { $message }

status-server-started = Live server running on { $addr }
status-server-start-error = Could not start live server: { $error }
status-server-stopped = Live server stopped
status-live-song-pushed = Now live: { $title }
status-url-copied = Copied URL


# Plugins settings & display routing
settings-nav-plugins = Plugins
settings-plugins-title = Plugins
settings-plugins-hint = Enable or disable built-in and external plugins and configure their default display routing targets.
settings-plugins-builtin-badge = Built-in
settings-plugins-default-targets = Default displays
settings-plugins-author-prefix = by
backstage-import-no-plugins = No import plugins are currently enabled. Enable an importer in Options > Plugins.
backstage-import-open-plugins = Open Plugin Settings

plugin-kind-import = Import
plugin-kind-export = Export
plugin-kind-display-addon = Display Addons
plugin-kind-content = Content
plugin-kind-data-source = Data Sources
plugin-kind-trigger = Triggers
plugin-kind-editor = Editor
plugin-kind-transition = Transitions

plugin-target-regie = Control
plugin-target-beamer = Beamer
plugin-target-stream = Stream
plugin-target-musician = Musician
plugin-target-audience = Audience
plugin-target-teleprompter = Teleprompter


# UI Font Family & Size
settings-theming-font-family-label = Interface font
settings-theming-font-family-default = Default (Built-in)
settings-theming-font-size-label = Interface font size
settings-theming-font-size-small = Small
settings-theming-font-size-normal = Normal
settings-theming-font-size-large = Large
settings-theming-font-size-larger = Larger
settings-theming-font-fallback-notice = Font '{ $requested }' is not available on this system — using fallback ({ $fallback }).


# Built-in plugin localized names & descriptions
plugin-builtin-import-songbookpro-name = SongbookPro v1
plugin-builtin-import-songbookpro-desc = Import songs and chords from SongbookPro archives (.sync, .sbpbackup) or single JSON song files (.json).
plugin-builtin-export-songbookpro-name = SongbookPro Export
plugin-builtin-export-songbookpro-desc = Export ProjectorCraft songs into SongbookPro-compatible JSON.
plugin-builtin-export-ai-lyrics-name = AI Lyrics Export (Suno / Udio)
plugin-builtin-export-ai-lyrics-desc = Export chord-free lyrics with [section] tags in full arrangement order for AI music tools like Suno or Udio (.txt).
plugin-builtin-export-chordpro-name = ChordPro Export
plugin-builtin-export-chordpro-desc = Export songs into standard ChordPro text files (.cho, .chopro, .chordpro) with metadata directives and sections.
plugin-builtin-export-chords-over-lyrics-name = Chords-over-Lyrics Export
plugin-builtin-export-chords-over-lyrics-desc = Export songs as monospaced Chords-over-Lyrics plain text (.txt) for editors and lead sheets.
plugin-builtin-export-songbeamer-name = SongBeamer Export
plugin-builtin-export-songbeamer-desc = Export songs into SongBeamer (.sng) format including Base64 chords, comments, verse order, and multilingual tracks.
plugin-builtin-export-openlyrics-name = OpenLyrics XML Export
plugin-builtin-export-openlyrics-desc = Export songs into OpenLyrics v0.9 XML (.xml) with chords, metadata, verse order, and multilingual verses.
plugin-builtin-export-opensong-name = OpenSong Export
plugin-builtin-export-opensong-desc = Export songs into OpenSong XML (.xml) with aligned chord lines, presentation order, and metadata.
plugin-builtin-export-musicxml-name = MusicXML Export
plugin-builtin-export-musicxml-desc = Export songs into MusicXML 4.0 (.musicxml) with harmony chords, lyrics, key, tempo, and rehearsal marks for notation software.
plugin-builtin-export-pdf-name = PDF / Print Sheet Export
plugin-builtin-export-pdf-desc = Export songs as clean printable A4 PDF lead sheets (proportional sans-serif or monospaced font) using ProjectorCraft's print layout.
plugin-builtin-addon-infobox-name = Info Box
plugin-builtin-addon-infobox-desc = Display announcement banners or info boxes on selected screens.
plugin-builtin-addon-clock-name = Stage Clock
plugin-builtin-addon-clock-desc = Render a clean local clock overlay on stage and projection displays.
plugin-builtin-content-image-name = Image
plugin-builtin-content-image-desc = Display full-screen images (.png, .jpg, .jpeg, .webp) with cover/contain scaling (defaults to Beamer and Stream, not Audience).
plugin-builtin-content-media-name = Audio / Video
plugin-builtin-content-media-desc = Play audio or video clips (.mp4, .webm, .mov, .mp3, .wav, .ogg, .flac, .m4a) with optional start/stop times, loop, and volume.
plugin-builtin-content-schedule-name = Announcements / Schedule
plugin-builtin-content-schedule-desc = Display a two-column table with date/time and free-text entries for announcements or schedules.
plugin-builtin-content-freetext-name = Free Text
plugin-builtin-content-freetext-desc = Display arbitrary multi-line free text as a standalone content slide (e.g. welcome notes or readings).
plugin-builtin-datasource-bible-name = Offline Bible (Zefania XML)
plugin-builtin-datasource-bible-desc = Search local Zefania XML Bible modules and send passages live.
plugin-builtin-trigger-webhook-name = HTTP Webhook Trigger
plugin-builtin-trigger-webhook-desc = Send opt-in HTTP webhook notifications when songs, sections, or blackout change.
plugin-builtin-editor-dummy-lyrics-name = Syllable Dummy Lyrics Generator
plugin-builtin-editor-dummy-lyrics-desc = Generate rhythmic placeholder lyrics matching a target syllable pattern.
plugin-builtin-transition-fade-name = Fade Transition
plugin-builtin-transition-fade-desc = Smooth cross-fade transition for native Beamer and browser displays.

live-beamer-window-hint = Drag to move onto projector · Double-click or F11: Fullscreen · Esc: Close


# Modules Tab, Presets & Clean Desk Live Mode
mode-modules = Modules
ribbon-group-server = Server
modules-title = Module Presets
modules-subtitle = Configure reusable overlay and content presets once, then drag & drop them into the Playlist or Overlay Channel.
modules-empty = No module presets yet.
modules-select-hint = Select a module preset or create a new one.
module-cmd-new = New
module-cmd-duplicate = Duplicate
module-new-default-name = New Module
module-copy-suffix = Copy
module-untitled = Untitled Module
module-field-name = Name
module-field-slug = Slug (optional)
module-field-kind = Module kind
module-kind-display-addon = Display Addon
module-kind-content = Content
module-field-kind-tooltip = A Display Addon is shown on top of currently displayed content, whereas Content is displayed as a standalone item.
module-field-plugin = Plugin
module-field-default-text = Default text
module-field-default-text-hint = Optional preset text...
module-field-live-override = Live text editable
module-field-live-override-hint = Allow minimal text override inside the Live Overlay Channel
module-field-countdown-seconds = Countdown duration
module-field-clock-text-hint = e.g. Starting in { "{mm:ss}" } or Current time: { "{HH:mm:ss}" }
module-clock-placeholders-tooltip =
    Text placeholders (using {"{"}...{"}"} or [...]):
    Clock: {"{HH:mm:ss}"} (14:05:32), {"{HH:mm}"} (14:05), {"{hh:mm a}"} (02:05 PM), {"{dd.MM.yyyy}"} (31.12.2026)
    Countdown: {"{HH:mm:ss}"} (01:05:09), {"{mm:ss}"} (05:09), {"{ss}"} (309), {"{time}"} (auto)
    Without placeholders, the time is appended automatically.
module-field-clock-mode = Mode
module-clock-mode-clock = Clock
module-clock-mode-duration = Countdown (duration)
module-clock-mode-target-time = Countdown (target time)
module-field-target-time = Target time
module-field-target-time-hint = Local wall-clock target time on this presentation computer (HH:MM or HH:MM:SS, e.g. 10:00:00)
module-target-time-already-passed = Target time has already passed today
module-target-time-invalid = Invalid format (use HH:MM or HH:MM:SS)
module-field-auto-advance = On expiry
module-field-auto-advance-hint = Automatically advance to the next module/item when time runs out (or if target time already passed)
module-field-media-uri = Media path / URI
module-field-content-heading = Heading (optional)
module-field-schedule-entries = Entries
module-schedule-col-when = Date / Time
module-schedule-col-text = Announcement / Text
module-schedule-add-row = Add entry
module-field-freetext-body = Free text
module-field-freetext-body-hint = Enter arbitrary multi-line text…
module-align-top-tooltip = Align top (enables this display)
module-align-middle-tooltip = Align center (enables this display)
module-align-bottom-tooltip = Align bottom (enables this display)
module-align-none-tooltip = Do not show on this display (unchecks routing)
module-align-none-label = Hidden
module-section-design = Design
module-field-text-color = Text color
module-field-bg-color = Background color
module-field-marquee = Marquee
module-field-marquee-hint = Scroll text continuously as a ticker
module-section-positions = Position per Display
module-section-routing = Default Display Routing
status-module-created = Created new module preset
status-module-duplicated = Duplicated module preset
status-module-saved = Saved module '{ $name }'
status-module-save-error = Could not save module: { $error }
status-module-deleted = Deleted module '{ $name }'

playlist-clear = Clear Playlist
playlist-add-group = Group
playlist-group-default-name = New Group
playlist-group-preset-intro = Intro
playlist-group-preset-worship = Worship
playlist-group-preset-message = Message
playlist-group-preset-announcements = Announcements
playlist-group-preset-outro = Outro
playlist-group-custom = Custom group…
playlist-group-rename-tooltip = Rename group (or double-click)
live-playlist-drop-hint = Drag songs or content modules here (click to send live)
live-playlist-empty = Drag & drop songs or content modules from the left sidebar to build your live playlist.
live-overlay-channel-title = Overlay Channel
live-overlay-channel-empty = Drag & drop Display Addon modules (e.g. Alert, Clock, Countdown) from the sidebar here.
live-overlay-channel-collapse = Collapse Overlay Channel
live-overlay-channel-expand = Expand Overlay Channel
live-overlay-start = Start
live-overlay-stop = Stop
live-overlay-show-tooltip = Show overlay
live-overlay-hide-tooltip = Hide overlay
live-overlay-update = Update
live-overlay-update-tooltip = Publish edited text to live displays now (or press Enter)
live-overlay-text-hint = Live text...
status-bar-server-on = Server: { $addr }
status-bar-server-off = Server: Off

# Slide pagination & multilingual display order
settings-display-max-lines = Max lines per slide
settings-display-max-lines-hint = Splits long verses into multiple slides (includes interleaved multilingual lines).
settings-display-max-lines-unlimited = Unlimited
settings-display-languages-label = Display languages (order)
settings-display-languages-hint = Line order for multilingual slides (e.g. 1st German, 2nd English, 3rd French). Counts toward max lines.
settings-display-languages-active-only = Active song language only
settings-display-languages-add = + Add language

# Team Chat plugin & Regie moderation UI
plugin-builtin-addon-team-chat-name = Team Chat
plugin-builtin-addon-team-chat-desc = Optional moderatable backstage team chat between Control, Musicians, and read-only Teleprompter.
settings-chat-regie-name-label = Control display name
settings-chat-regie-name-hint = Control, Tech, ...
live-chat-title = Team Chat
live-chat-pause = Pause chat
live-chat-resume = Resume chat
live-chat-paused-banner = Chat is currently paused.
live-chat-participants = Connected participants
live-chat-no-participants = No musicians or teleprompter connected.
live-chat-read-only = read-only
live-chat-mute = Mute
live-chat-unmute = Unmute
live-chat-empty = No messages yet.
live-chat-recipient-label = To:
live-chat-recipient-all = All
live-chat-input-hint = Message...
live-chat-send = Send

# Users, Role-Based Auth, OS Keyring & QR Code
settings-nav-users = Users
settings-server-manage-users = Manage users & PINs...
settings-server-copy-url-tooltip = Copy URL
settings-server-qr-tooltip = Show QR code
settings-users-title = Users & Access Control
settings-users-hint = Manage role-based logins and PINs for browser displays. PINs are stored exclusively as Argon2id hashes — never in plaintext.
settings-users-keyring-ok = OS Keyring active: session signing key is stored securely in your operating system keyring.
settings-users-keyring-fallback = OS Keyring unavailable on this system: using Argon2id hashes in users.json (no plaintext) with a local in-memory session key.
settings-users-policy-heading = Access & Privacy
settings-users-require-audience-pin = Protect /audience access with login & PIN
settings-users-require-projector-pin = Protect /projector access with login & PIN
settings-users-audience-max-slots = Max. guest slots (optional):
settings-users-show-cookie-notice = Show technical session-cookie notice on login page
settings-users-accounts-heading = Accounts
settings-users-empty = No user accounts yet. Add an account below so musicians or the teleprompter can sign in.
settings-users-col-slots = Max. Slots
settings-users-change-pin = Change PIN
settings-users-new-pin = New PIN:
settings-users-delete-tooltip = Delete user account
settings-users-new-heading = New User
settings-users-field-username = Login (username)
settings-users-field-display-name = Display name
settings-users-field-pin = PIN
settings-users-field-role = Role
settings-users-field-max-slots = Max. slots (optional)
settings-users-add-button = Add user
settings-users-role-regie = Control (Regie)
settings-users-role-projector = Projector / Beamer
settings-users-role-musician = Musician
settings-users-role-teleprompter = Teleprompter
settings-users-role-audience = Audience
status-user-added = Added user '{ $username }'
status-user-pin-updated = Updated user PIN
status-user-removed = Removed user account

# Backstage Info — External Components (SBOM)
backstage-info-external-title = External Components (SBOM)
backstage-info-external-subtitle = Transparent list of third-party libraries, icons, and fonts embedded directly from docs/SBOM.md.
backstage-info-sbom-col-name = Component
backstage-info-sbom-col-version = Version
backstage-info-sbom-col-license = License
backstage-info-sbom-col-link = Link
backstage-info-sbom-open-link = Website
backstage-info-external-plugins-note = Third-party plugins automatically appear here when they declare external dependencies in their PluginManifest SBOM.
backstage-info-sbom-open-url = Open link
backstage-info-sbom-copy-url = Copy link address

# Built-in Beamer screen, editable cookie notice, and localized validation/server/chat errors
settings-display-role-beamer = Beamer Screen
settings-display-beamer-badge = Built-in window
settings-users-cookie-notice-text-label = Cookie notice text on login page:
settings-users-cookie-notice-default = Notice: Sign-in uses only a strictly necessary technical session cookie (HttpOnly, SameSite=Lax). No tracking and no third-party data sharing.
settings-users-display-name-hint = Max (Guitar)
settings-users-pin-hint = min. 4 characters
error-user-empty-username = Username must not be empty.
error-user-duplicate-username = Username '{ $username }' already exists.
error-user-pin-too-short = PIN must be at least { $min } characters long.
error-user-hashing-failed = Failed to hash PIN: { $error }
error-user-not-found = User account not found.
error-user-save-failed = Could not save users.json: { $error }
error-chat-plugin-disabled = Team Chat plugin is currently disabled.
error-chat-paused = Chat is currently paused.
error-chat-read-only = Teleprompter is read-only and cannot send messages.
error-chat-muted = This user is muted.
error-chat-recipient-forbidden = Musicians cannot send messages to the teleprompter.
error-chat-empty-message = Message text cannot be empty.
error-chat-message-too-long = Message exceeds maximum length of { $max } characters.
error-chat-rate-limited = Too many messages — please wait { $seconds }s before sending again.
error-server-empty-bind-host = Bind host must not be empty.
error-server-invalid-host = Invalid host '{ $host }'.
error-server-addr-in-use = Address { $addr } is already in use.
error-server-permission-denied = Permission denied when binding { $addr }.
error-server-resolve-failed = Could not resolve host '{ $host }': { $error }
error-server-bind-failed = Could not bind { $addr }: { $error }
error-server-runtime-init = Could not initialize server runtime: { $error }
settings-server-network-refresh = Detect IPs
settings-server-public-host-auto = Auto

# Song schema & properties reorganization
song-subtitle = Subtitle
properties-section-notes = Notes
properties-section-release = Release
properties-album = Album
properties-track-number = Track no.
properties-section-order = Section order
properties-section-order-empty = No sections yet
properties-section-order-tooltip = Controlled by the ChordPro structure or Arrangement Editor.
properties-section-order-raw-tooltip = Section order not detected. Try auto-detecting sections in the ChordPro Editor or assign them manually.
properties-references-tooltip = Catalog and songbook references, e.g. hymnal numbers (EG 465, Songbook #123).
properties-type-other = Other…
properties-custom-type-hint = Custom type…
properties-custom-scheme-hint = Custom scheme…
plugin-builtin-import-openlyrics-name = OpenLyrics XML
plugin-builtin-import-openlyrics-desc = Import songs, multilingual verses, and chords from OpenLyrics XML files (.xml, v0.8/v0.9).
plugin-builtin-import-opensong-name = OpenSong
plugin-builtin-import-opensong-desc = Import single OpenSong XML files (no extension, .xml, .ons) or complete OpenSongApp library backups (.osb).
plugin-builtin-import-openlp-name = OpenLP (v2 / v3)
plugin-builtin-import-openlp-desc = Import song libraries from OpenLP v2 and v3 SQLite databases (.sqlite, .sqlite3, .db), including authors, songbooks, topics, verse order, and chords.
plugin-builtin-import-quelea-name = Quelea (.qsp / .xml)
plugin-builtin-import-quelea-desc = Import songs, chords, and multilingual translations from Quelea Song Packs (.qsp) or Quelea XML files (.xml).
plugin-builtin-import-propresenter-name = ProPresenter 5 / 6 (.pro5, .pro6)
plugin-builtin-import-propresenter-desc = Import songs, CCLI metadata, slide groups, and arrangements from ProPresenter 5/6 files (.pro5, .pro6) and bundles (.pro5x, .pro6x).
plugin-builtin-import-powerpraise-name = PowerPraise 3 (.ppl)
plugin-builtin-import-powerpraise-desc = Import songs, sections, presentation order, copyright/source info, and optional translations from PowerPraise 3 XML files (.ppl).
plugin-builtin-import-pptx-name = PowerPoint / DeckCraft (.pptx)
plugin-builtin-import-pptx-desc = Import plain text slides from PowerPoint or DeckCraft presentations (.pptx) with automatic Chorus deduplication (ignores images, styling, and animations).
plugin-builtin-import-rtf-name = Rich Text Format (.rtf)
plugin-builtin-import-rtf-desc = Import lyrics, optional chords-over-lyrics, and document metadata from Rich Text Format files (.rtf).
plugin-builtin-import-lrc-name = LyRiCs (.lrc)
plugin-builtin-import-lrc-desc = Import synchronized lyrics, ID metadata (title, artist, album, duration), and Enhanced LRC files (.lrc) with automatic Chorus deduplication.
plugin-builtin-import-lyricsfile-name = Lyricsfile / LRCLIB (.lyricsfile.yaml, .yaml)
plugin-builtin-import-lyricsfile-desc = Import plain, line-synced, and word-synced lyrics plus metadata from Lyricsfile / LRCLIB YAML files (.lyricsfile.yaml, .yaml, .yml) or copy & paste.
plugin-builtin-import-subtitles-name = YouTube Subtitles (.vtt, .srt)
plugin-builtin-import-subtitles-desc = Import lyrics from WebVTT (.vtt) and SubRip (.srt) subtitle files (including YouTube auto-captions with roll-up deduplication and automatic Chorus detection).
plugin-builtin-import-ultrastar-name = UltraStar Deluxe / Karedi (.txt)
plugin-builtin-import-ultrastar-desc = Import lyrics, metadata, BPM, duets (P1/P2), and sections from UltraStar Deluxe / Karedi karaoke text files (.txt) or copy & paste.
plugin-builtin-import-audio-tags-name = Audio / Media Tags (.mp3, .flac, .ogg, .opus, .wav, .m4a)
plugin-builtin-import-audio-tags-desc = Import metadata tags (title, artist, album, year, BPM, key, duration, ISRC, and optional embedded lyrics) from audio files to create a new song or enrich the currently open song.
dialog-audio-tags-title = Import Audio / Media Tags
dialog-audio-tags-body = Metadata tags were extracted from '{ $filename }'. Would you like to enrich the currently open song or create a new song?
dialog-audio-tags-preview-label = Detected tags:
dialog-audio-tags-lyrics-present = Embedded lyrics found (will be imported if the song has no lyrics yet)
dialog-audio-tags-lyrics-absent = No embedded lyrics found (metadata tags only)
dialog-audio-tags-merge = Enrich open song “{ $title }” (fill missing tags)
dialog-audio-tags-create-new = Create new song in library
status-audio-tags-merged = Enriched “{ $title }” with { $count } tag field(s) from audio file (unsaved).
status-audio-tags-no-new-fields = “{ $title }” already has values for all detected audio tags.
status-audio-tags-cancelled = Audio tag import cancelled.
plugin-builtin-import-karaoke-midi-name = MIDI Karaoke (.kar, .mid)
plugin-builtin-import-karaoke-midi-desc = Import embedded lyrics, tempo, key, time signature, and Yamaha XF chords from Karaoke MIDI files (.kar, .mid, .midi).
plugin-builtin-import-musicxml-name = MusicXML (.musicxml, .xml)
plugin-builtin-import-musicxml-desc = Import lyrics, harmony chords, key, tempo, time signature, and rehearsal sections from MusicXML scores (.musicxml, .xml).
plugin-builtin-import-lilypond-name = LilyPond (.ly)
plugin-builtin-import-lilypond-desc = Import lyrics, chordmode chords, key, tempo, time signature, and stanzas from LilyPond notation files (.ly).
plugin-builtin-import-guitarpro-name = Guitar Pro (.gp, .gpx, .gp5)
plugin-builtin-import-guitarpro-desc = Import lyrics, metadata, key, tempo, time signature, and chords from Guitar Pro 5/6/7/8 files (.gp, .gpx, .gp5; not GPS .gpx tracks).
settings-pptx-first-slide-label = First slide handling
settings-pptx-first-slide-ask = Ask every time
settings-pptx-first-slide-use-title = Always use as song title
settings-pptx-first-slide-as-section = Always import as song section
dialog-pptx-first-slide-title = PowerPoint / DeckCraft — First Slide
dialog-pptx-first-slide-body = Should the first slide be treated as a title slide (used as the song title instead of a lyric section)?
dialog-pptx-first-slide-preview-label = Preview of slide 1:
dialog-pptx-first-slide-yes = Yes — use first slide as song title
dialog-pptx-first-slide-yes-always = Yes, always — use as song title and don't ask again
dialog-pptx-first-slide-no = No — import first slide as song section as well
status-pptx-import-cancelled = PowerPoint import cancelled.
plugin-builtin-import-songselect-chordpro-name = CCLI SongSelect (ChordPro)
plugin-builtin-import-songselect-chordpro-desc = Import songs, CCLI metadata, sections, and chords from CCLI SongSelect ChordPro files (.txt, .cho, .chopro, .chordpro, .pro).
plugin-builtin-import-songbeamer-name = SongBeamer (.sng)
plugin-builtin-import-songbeamer-desc = Import songs, multilingual tracks, Base64 chords, and notes from SongBeamer files (.sng).
plugin-builtin-import-onsong-name = OnSong (.onsong)
plugin-builtin-import-onsong-desc = Import songs, metadata headers, Flow arrangements, and chords-over-lyrics from OnSong files (.onsong, .txt).
plugin-builtin-import-chords-over-lyrics-name = Chords-over-Lyrics (Text)
plugin-builtin-import-chords-over-lyrics-desc = Import generic chords-over-lyrics text charts (via copy & paste or .txt files) without requiring metadata headers.
plugin-builtin-import-ai-lyrics-name = AI Lyrics (Suno / Udio / Text)
plugin-builtin-import-ai-lyrics-desc = Import AI-style lyric sheets (Suno, Udio, etc. via .txt or copy & paste) with descriptive [section] tags and automatic deduplication.
backstage-import-paste-heading = Or paste directly (Copy & Paste)
backstage-import-paste-title-label = Song title (optional):
backstage-import-paste-title-hint = Leave blank if included in the pasted text
backstage-import-paste-text-hint = Paste chords-over-lyrics, OnSong, or AI lyrics text here…
backstage-import-paste-run-button = Import from text

# Group templates & portable media backgrounds
group-template-cmd-new = New Group Template
group-template-new-default-name = New Group
group-templates-section-title = Group Templates
group-templates-empty = No group templates yet.
group-template-untitled = Untitled Group Template
group-template-preview-line-1 = Sample lyric line one
group-template-preview-line-2 = Inherited background & contrast
group-template-field-bg-image = Background Image
group-template-pick-image = Choose Image…
group-template-clear-image = Clear
group-template-no-image = No image
group-template-media-portable-hint = Selected images are copied into the portable media/ folder inside the library.
group-template-field-scrim = Dimming Scrim
group-template-field-scrim-hint = Darkens the background image so lyrics remain easy to read.
group-template-field-header-color = Group Accent (Control)
group-template-color-override = Override
group-template-field-highlight-color = Highlight / Heading Color
group-template-routing-hint = Background images are sent only to Beamer & /projector (/audience saves bandwidth, /stream stays transparent).
module-field-inherit-group-bg = Group Background
module-field-inherit-group-bg-hint = Inherit background image and colors from the enclosing group template
status-group-template-duplicated = Group template duplicated.
status-group-template-saved = Saved group template "{$name}".
status-group-template-save-error = Could not save group template: {$error}
status-group-template-deleted = Deleted group template "{$name}".
file-dialog-pick-bg-image = Select Background Image
file-dialog-filter-images = Images (PNG, JPG, WebP)
status-bg-image-imported = Background image copied to library: {$path}
status-bg-image-import-error = Could not import background image: {$error}
playlist-group-template-none = Default Style
playlist-group-template-tooltip = Choose group template for inherited background

# Multiple persisted sessions
session-default-name = Default Session
session-new-default-name = New Session
session-untitled = Untitled Session
session-cmd-new = New Session
session-field-name = Session
session-field-name-hint = e.g. Sunday Service, Band Rehearsal, Concert…
session-field-date = Date
session-field-notes = Notes
session-field-notes-hint = Optional service notes…
status-session-saved = Saved session "{$name}".
status-session-save-error = Could not save session: {$error}
status-session-switched = Switched to session: {$name}
status-session-created = Created session "{$name}".
status-session-duplicated = Duplicated session "{$name}".
status-session-deleted = Deleted session "{$name}".
dialog-delete-session-title = Delete session?
dialog-delete-session-body = Do you really want to permanently delete the session "{$name}"?

# Split Image vs Audio/Video content modules & Text Outline
file-dialog-pick-content-image = Select Image File
file-dialog-pick-av-media = Select Audio or Video File
file-dialog-filter-av = Audio / Video (MP4, WebM, MOV, MP3, WAV, OGG, FLAC, M4A)
status-media-file-imported = Media file copied to library: {$path}
status-media-file-import-error = Could not import media file: {$error}
module-field-image-file = Image File
module-field-image-fit = Image Scaling
module-image-fit-cover = Fill (Cover)
module-image-fit-contain = Fit (Contain)
module-field-image-caption = Caption (optional)
module-field-image-caption-hint = Optional caption along the bottom edge…
module-field-av-file = Audio / Video File
module-av-pick-file = Choose File…
module-av-formats-hint = Supported: .mp4, .webm, .mov, .mp3, .wav, .ogg, .flac, .m4a (copied into media/)
module-field-av-start-stop = Start / Stop Time
module-av-start-label = Start
module-av-stop-label = Stop
module-av-stop-hint = until end
module-av-timecode-invalid = Invalid timecode (use MM:SS or HH:MM:SS)
module-av-stop-before-start = Stop time must be after start time.
module-field-av-playback = Playback
module-av-loop = Loop
module-av-mute = Mute
settings-theming-text-outline = Text Outline
settings-theming-text-outline-hint = Draws a crisp outline around lyrics on Beamer, /projector, and /stream for high legibility over bright or busy backgrounds.
settings-theming-text-outline-enable = Enable outline
