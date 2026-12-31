# Which song text files can be imported to ProjectorCraft?

In general, the most commonly used song file and song database formats from church worship, karaoke, music notation, and general lyrics software can be imported. Depending on the capabilities of the source format, ProjectorCraft imports metadata (e.g., title, artist, album, copyright, CCLI/ISRC numbers, key, BPM), lyrics, chords, arrangements, and even multiple language layers.

Keep in mind that ProjectorCraft is primarily designed for presenting song lyrics in church services, gatherings, and small band concerts. To keep maintenance effort for technicians low, visual formatting such as fonts, font sizes, margins/paddings, colors, images, animations, and inline styles (bold, italic, underline, etc.) is intentionally stripped on import. Styling is configured centrally per display in the application settings.

## Supported Import Formats

### Generic, Text & Media Formats

| Format | Extensions | Copy & Paste | Imported Content | Notes |
| --- | --- | :---: | --- | --- |
| **AI Lyrics (Suno / Udio / Text)** | `.txt` | Yes | Lyrics, descriptive `[section]` labels, auto-deduplicated arrangement | Recognizes descriptive tags like `[instrumental intro]` or `[wild piano solo]` |
| **Audio / Media File Tags** | `.mp3`, `.flac`, `.ogg`, `.opus`, `.wav`, `.m4a`, `.mp4`, `.aac`, `.aiff`, `.aif`, `.wv`, `.ape`, `.mpc`, `.spx`, `.dsf`, `.dff` | No | Metadata (title, artist, album, year, BPM, key, duration, ISRC, MusicBrainz), optional embedded lyrics | Can create a new song or non-destructively enrich the currently open song |
| **Chords-over-Lyrics (Text)** | `.txt` | Yes | Lyrics, chords, sections | Generic chords-over-lyrics text charts without required metadata headers |
| **PowerPoint / DeckCraft** | `.pptx` | No | Plain slide text, auto-deduplicated Chorus | Ignores styling, images, and animations; optional prompt for slide 1 as title slide |
| **Rich Text Format (RTF)** | `.rtf` | No | Lyrics, optional chords-over-lyrics, document metadata (`\info`) | Strips visual RTF styling |

### Worship & Presentation Software

| Format | Extensions | Copy & Paste | Imported Content | Notes |
| --- | --- | :---: | --- | --- |
| **CCLI SongSelect (ChordPro)** | `.txt`, `.cho`, `.chopro`, `.chordpro`, `.pro` | No | Lyrics, chords, CCLI number, metadata, sections | Also imports standard ChordPro files |
| **OnSong** | `.onsong`, `.txt` | Yes | Lyrics, chords, metadata headers, `Flow` arrangements | Supports both inline ChordPro and chords-over-lyrics |
| **OpenLP (v2 / v3)** | `.sqlite`, `.sqlite3`, `.db` | No | Full library: lyrics, chords, authors, songbooks, topics, verse order | Supports both OpenLP v2 and v3 SQLite database schemas |
| **OpenLyrics XML** | `.xml` | No | Lyrics, chords, metadata, multilingual tracks | Supports OpenLyrics v0.8 / v0.9 |
| **OpenSong / OpenSongApp** | *(no ext.)*, `.xml`, `.ons`, `.osb` | No | Lyrics, chords, metadata, presentation order, categories | `.osb` imports complete OpenSongApp ZIP library backups |
| **PowerPraise 3** | `.ppl` | No | Lyrics, sections, presentation order, copyright/source, bilingual translations | PowerPraise 3 XML format (legacy binary `< v3` not supported) |
| **ProPresenter 5 / 6** | `.pro5`, `.pro6`, `.pro5x`, `.pro6x` | No | Lyrics, CCLI metadata, slide groups, arrangements | Supports single XML files and ZIP bundles |
| **Quelea** | `.qsp`, `.xml` | No | Lyrics, chords, metadata, multilingual translations | Supports `.qsp` song packs (ZIP) and standalone XML files |
| **SongBeamer** | `.sng` | No | Lyrics, Base64 chords, metadata, notes, multilingual tracks | Strips font/color formatting tags |
| **SongbookPro v1** | `.sync`, `.sbpbackup`, `.json` | No | Full library or single song: lyrics, chords, metadata, references | Supports full backups and single SongbookPro JSON exports |

### Music Notation, Karaoke & Subtitles

| Format | Extensions | Copy & Paste | Imported Content | Notes |
| --- | --- | :---: | --- | --- |
| **Guitar Pro (v5 / v6 / v7 / v8)** | `.gp`, `.gpx`, `.gp5` | No | Lyrics, metadata, key, tempo, time signature, chords | `.gp` (GP7/8), `.gpx` (GP6 container — *not* GPS `.gpx` tracks), `.gp5` (GP5) |
| **LilyPond** | `.ly` | No | Lyrics, `\chordmode` chords, key, tempo, time signature, stanzas | Commonly exported from MuseScore, Sibelius, Finale, or Frescobaldi |
| **LyRiCs (LRC / Enhanced LRC)** | `.lrc` | Yes | Lyrics, ID metadata (title, artist, album, duration), auto-deduplicated Chorus | Strips line & word timestamps cleanly |
| **Lyricsfile / LRCLIB (YAML)** | `.lyricsfile.yaml`, `.yaml`, `.yml` | Yes | Plain, line-synced, and word-synced lyrics, metadata, duration, LRCLIB ID | Supports official Lyricsfile 1.0 YAML and flat LRCLIB API YAML exports |
| **MIDI Karaoke** | `.kar`, `.mid`, `.midi` | No | Embedded lyrics, tempo, key, time signature, Yamaha XF chords | Supports standard MIDI lyrics and Tune 1000 `.kar` files |
| **MusicXML** | `.musicxml`, `.xml` | No | Lyrics (multi-verse), `<harmony>` chords, key, tempo, time signature, rehearsal marks | Supports `<score-partwise>`, `<score-timewise>`, and `.mxl` containers |
| **UltraStar Deluxe / Karedi / YASS** | `.txt` | Yes | Lyrics, metadata, BPM, duets (`P1`/`P2`), auto-deduplicated Chorus | Supports UltraStar v1.0–v2.0, relative timing, and leading/trailing spaces |
| **YouTube Subtitles (WebVTT / SubRip)** | `.vtt`, `.srt` | Yes | Lyrics, language header, approximate duration, auto-deduplicated Chorus | Cleans YouTube auto-caption roll-up duplicates, inline tags, and `[Music]` markers |

## Unsupported Formats

| Format | Reason |
| --- | --- |
| **EasyWorship** (`Songs.db` / `SongWords.db`, `.ewsx`) | Split across multiple proprietary/undocumented database files; too fragile without official schema |
| **PraiseBox** (`.pbl`) | Proprietary Microsoft Access (Jet/MDB) database format requiring Access Runtime |
| **PraiseMaster** (`.pml`, `.dat`) | Legacy proprietary format without public specification or open reference parsers |
| **ProPresenter 7+** (`.pro`) | Proprietary Protobuf binary format without public schema |

# Which song formats can ProjectorCraft export?

ProjectorCraft avoids vendor lock-in: you can export your songs cleanly to standard text, worship, notation, and printable formats. All export plugins are **disabled by default** to keep the UI uncluttered and can be enabled on demand under **File → Options → Plugins** (and then used via **File → Export**).

## Supported Export Formats

| Format | Extensions | Clipboard Copy | Exported Content | Notes |
| --- | --- | :---: | --- | --- |
| **AI Lyrics (Suno / Udio)** | `.txt` | Yes | Chord-free lyrics with `[Section]` tags in expanded arrangement order | Ready to paste directly into AI music generators such as Suno or Udio without metadata clutter |
| **ChordPro** | `.cho`, `.chopro`, `.chordpro` | Yes | Full native ChordPro lyrics, chords, sections, and metadata directives (`{title}`, `{key}`, `{tempo}`, `{capo}`, `{ccli}`, …) | Standard interoperable format for lead-sheet apps |
| **Chords-over-Lyrics** | `.txt` | Yes | Monospaced plain-text chord lines aligned above lyrics, section headers, and basic metadata | Fixed-width spacing ensures reliable alignment in any plain-text editor |
| **MusicXML 4.0** | `.musicxml`, `.xml` | No | `<score-partwise>` XML with `<harmony>` chords, lyrics, key, tempo, time signature, and rehearsal marks | Openable in MuseScore, Sibelius, Finale, Dorico, and Noteflight |
| **OpenLyrics XML** | `.xml` | No | OpenLyrics v0.9 XML with inline `<chord/>` tags, metadata, `<verseOrder>`, and all language layers | Widely supported by open-source worship projection software |
| **OpenSong** | `.xml` | No | OpenSong XML with `[V1]`/`[C]` sections, `.` chord lines, ` ` lyric lines, presentation order, and metadata | Compatible with OpenSong and OpenSongApp |
| **PDF / Print Lead Sheet** | `.pdf` | No | Printable A4 song sheet with title/metadata header, section accent bars, chords above lyrics, copyright/CCLI footer, and page numbers | Supports both **Proportional (Sans-Serif)** and **Monospace (Courier)** fonts, optional chord toggle; shared with the **Print** button |
| **SongBeamer** | `.sng` | No | UTF-8 SongBeamer file with Base64 `#Chords` & `#Comments`, `#VerseOrder`, CCLI/metadata, and multilingual tracks (`#LangCount`) | Cleanly round-trips with SongBeamer |

# Where can I get song texts?

ProjectorCraft is not affiliated with any of the websites listed below, but it can import most of the lyrics, chord sheets, and export formats commonly found on them. Please always respect copyright and licensing terms (such as CCLI) when using lyrics in public gatherings.

### Worship & Hymns

| Website | Typical Format | Recommended Importer / Method | Notes |
| --- | --- | --- | --- |
| [**evangeliums.net**](https://www.evangeliums.net) | Plain lyrics | Copy & Paste (Editor) | Unformatted lyrics |
| [**hymnary.org**](https://hymnary.org) | Plain lyrics | Copy & Paste (Editor) | Unformatted lyrics & public-domain hymns |
| [**praisecharts.com**](https://www.praisecharts.com) | Plain lyrics (plus paid chord sheets) | Copy & Paste (Editor) / ChordPro | Free previews are unformatted lyrics |
| [**sermon-online.com**](https://www.sermon-online.com) | Plain lyrics | Copy & Paste (Editor) | Unformatted lyrics |
| [**worshipleaderapp.com**](https://worshipleaderapp.com) | OpenLP (`.sqlite`), OpenSong (`.osb` / XML), Quelea (`.qsp`) | OpenLP / OpenSong / Quelea | Offers complete, regularly updated multi-language song databases for bulk download (e.g. [song database downloads](https://worshipleaderapp.com/de/songdatenbank-herunterladen/)) that can be imported directly into ProjectorCraft |
| [**worshiptogether.com**](https://www.worshiptogether.com) | Chords-over-Lyrics & ChordPro | Chords-over-Lyrics / ChordPro | Supports both chord charts and ChordPro exports |

### Chords, Tabs & Sheet Music

| Website | Typical Format | Recommended Importer / Method | Notes |
| --- | --- | --- | --- |
| [**chordify.net**](https://chordify.net) | Unstructured chord sheets | Copy & Paste (manual cleanup) | Usually requires significant manual formatting |
| [**cifraclub.com.br**](https://www.cifraclub.com.br) | Chords-over-Lyrics | Chords-over-Lyrics (Text) | Copy & Paste |
| [**e-chords.com**](https://www.e-chords.com) | Chords-over-Lyrics | Chords-over-Lyrics (Text) | Copy & Paste |
| [**lacuerda.net**](https://lacuerda.net) | Chords-over-Lyrics | Chords-over-Lyrics (Text) | Spanish-language chord charts; Copy & Paste |
| [**noteflight.com**](https://www.noteflight.com) | MusicXML (`.xml`), MIDI (`.mid`) | MusicXML / MIDI Karaoke | Export own or exportable scores as MusicXML (recommended) or MIDI; Copy & Paste from the web score viewer produces fragmented syllables, and commercial Marketplace scores do not allow export |
| [**ukulele-tabs.com**](https://www.ukulele-tabs.com) | Chords-over-Lyrics | Chords-over-Lyrics (Text) | Copy & Paste |
| [**ultimate-guitar.com**](https://www.ultimate-guitar.com) | Chords-over-Lyrics | Chords-over-Lyrics (Text) | Copy & Paste |

### Lyrics Databases, Public Domain & AI

| Website | Typical Format | Recommended Importer / Method | Notes |
| --- | --- | --- | --- |
| [**azlyrics.com**](https://www.azlyrics.com) | Plain lyrics | Copy & Paste (Editor) | Unformatted lyrics |
| [**genius.com**](https://genius.com) | `[Section]`-tagged lyrics (no chords) | AI Lyrics (Text) | Bracketed section headers like `[Verse 1]`, `[Chorus]` |
| [**lrclib.net**](https://lrclib.net) | YAML / LRC | Lyricsfile / LRCLIB (YAML) or LRC | Direct file import or Copy & Paste |
| [**lyrics.com**](https://www.lyrics.com) | Plain lyrics | Copy & Paste (Editor) | Unformatted lyrics |
| [**musixmatch.com**](https://www.musixmatch.com) | Structured lyrics (no chords) | Copy & Paste (Editor) | Loosely structured without chords |
| [**suno.com**](https://suno.com) | `[Section]`-tagged lyrics (no chords) | AI Lyrics (Text) | AI music platform where users generate their own songs |
| [**wikisource.org**](https://www.wikisource.org) | Plain lyrics (no chords) | Copy & Paste (Editor) | Public-domain texts and traditional songs |

# Trouble shooting

## My text formatting is lost when importing my library!

Yes, the importer will not import formatted lyric tests and even remove any text formatting. Why? Well, imagine you have literally thousands of files and want to change the font or color of all these. Having the text format options in one place keeps maintenance efforts low and your song library at a neat, handy level.

## This or that button does nothing. Help!

Well, ProjectorCraft is still work in progress, far away from a production-ready product. There are things that won't work yet, there are things that do not work as expected, and you will experience bugs.