# Where to go on

Written on 27 December 2026, when work paused, and brought up to 0.5.0-beta.4 on 1 January 2027. Nothing is half built: every branch is merged. Whoever goes on begins here.

## First: what people report

What a person hits goes before anything below. These parts are new and were only tried by us or by one or two people:

| What | Not tried yet |
|---|---|
| Cutting by the text | A real recording full of filler words, Whisper, Windows and Mac by hand |
| VST2 and 32 bit plugins | Any real 32 bit plugin, plugins on a dense screen, one that follows the tempo |
| "Try again" for slow plugins | The plugin that made us build it, Audio Clean-up Assistant |
| Tempo "From the music" | Real music |
| Keys kept by the system | An update on a Mac, it will probably ask again |
| A new size of the window while something is exported | Windows by hand, the crash it repairs came from there |
| `.rustcut` files open with a double click | Windows by hand, KDE and GNOME |
| Dragging files out of the window, panels in windows of their own | Windows by hand, two screens |
| Voices that read texts | A Russian voice on Windows, a Mac by hand, anybody's ears |
| Beeps over words | Anybody's ears, a real recording with swearing |
| Spelling | Windows and Mac by hand |
| Styles of single words, bent and vertical text, shapes behind text, counters, credits | Windows and Mac by hand, real fonts of people, a whole export by eye, 3D letters on a curve |
| Clicking on an object | A computer with nothing else to do, long clips, photos |
| Scene changes | Films with much movement. The trailer of Sintel works |
| Packs from others | A pull request from a stranger, a template in a pack |
| Takes in one place, marks for repeated shots, chosen tracks | Windows and Mac by hand, real footage, an export with takes |
| Comb lines, turned files, stretched pixels | A real old recording |
| Search in everything that was said | Hours of real speech |
| Key sequences, keys per panel, buttons of the mouse | A real mouse with side buttons |
| The crash report with the crab | A real crash on Windows |
| One clip with the colours of another | Two real cameras |
| "Open with" for videos | Windows by hand, KDE and GNOME, does the usual player stay |
| What an export found: black, silent, too loud | Finished films of people |
| Several cameras, voice recording, beats | Real cameras, microphones and songs |
| Exports that copy ("Original") | Players on Windows, phones, browsers, televisions, footage of real cameras |
| Highlights | A real stream. How loud is loud stands in `LEAST` and `unusual()`, src/model/highlights.rs |
| Recordings with zoom, mouse and keys | Windows by hand, several screens, a German keyboard |
| A timeline for other editors | Premiere, Resolve and Final Cut themselves |
| One-click edits, 26 effects | Real songs, a real graphics card |
| Morph cut | A real graphics card, more than one interview |
| A song taken apart | A real graphics card, the Mac |
| For weak computers | A real weak laptop |
| Gamepads, MIDI controllers, jog wheels | Any real one |
| Recording on Wayland and the Mac | KDE, sway, a graphics card, two screens. On the Mac only the first picture was seen, at GitHub |
| Screen readers | Narrator, NVDA, VoiceOver, Orca |
| Rough cut, search by description | Phone footage, 4K, HDR, hours of it, a real song, Windows and the Mac |
| The eleven sounds made by rustcut | Ears |
| Datamosh, displacement | A real graphics card, Windows and the Mac |
| Control by an AI | Windows and the Mac, Claude Desktop, real footage |
| The export window with goals | Windows and the Mac, uploads of its files |
| Installers | The setup was tried by a script on Windows, the disk image by one on a Mac, the .deb not at all as a whole |
| Nine languages | Anybody who speaks them |

## Then, in this order

1. **It runs on more computers:** Intel graphics, laptops without a graphics card, 8 GB of memory.
2. **Short videos and gameplay:** what people say to the edits, highlights and recordings of 0.5.
3. **Text:** text along a drawn line, voices that sound better than those of the system, translating captions (needs an engine of its own).
4. **Handing it out:** a certificate, so that Windows does not warn about the installer, crash reports one reads first, files built at GitHub.
5. **Languages:** people who read the nine that a machine translated. Then Arabic and Urdu, which need the window mirrored.

The rest is in [ROADMAP.md](../ROADMAP.md). What only film studios and teams need stands under "After 1.0" there. Smaller things for one or two evenings are in [issue 4](https://github.com/rustcut/rustcut/issues/4).

## Known and left

- Overlapping cuts in the text that are taken back in a mixed order can leave a picture or a caption a little beside its place. Film and voices never. Undo is exact.
- Words cut on a track that is locked when they come back are only recovered with undo.
- Captions made while two people talk mix their words.
- Keys pressed in a plugin's own window do not reach rustcut, and on Linux these windows need X11 or XWayland.
- Followers of a ticker with a gap go with one of its copies.
- Export in a thumbnail project makes a video of five seconds.
- In an MP4 with a variable frame rate, jumping to the last frame before a key frame can show the next one.
- A video is opened by ffmpeg with all rights of the user. A closed room for it is wanted before 1.0.

## How we work

[START.md](START.md) for building, [LEAD.md](LEAD.md) for merging and releasing. After one changed line in the window the tests are built in about 8 seconds on the busy build machine, below it in 16, see "Two crates" in [DECISIONS.md](DECISIONS.md). `tools/try-linux.sh` and `tools/try-windows.sh` run everything at GitHub, `tools/shot.sh` opens the window and presses buttons by their names. The file version is 22, 23 is for recordings with notes of the mouse, edits and the animations of 0.5, the next thing an older rustcut can not read takes 24, in the order of the releases (17 and 18 were never used).

Only the owner can sign a release. Everything else can be done by anybody with a pull request.
