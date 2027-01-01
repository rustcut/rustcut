# Where to go on

Written on 27 December 2026, when work paused, and brought up to 0.4.0-beta.9 on 1 January 2027. Nothing is half built: every branch is merged. Whoever goes on begins here.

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

## Then, in this order

1. **It runs on more computers:** Intel graphics, laptops without a graphics card, 8 GB of memory.
2. **Short videos and gameplay:** show key presses and zoom on clicks in a recording, find highlights.
3. **Text:** text along a drawn line, voices that sound better than those of the system, translating captions (needs an engine of its own).
4. **Handing it out:** an installer that Windows does not warn about, crash reports one reads first, files built at GitHub.
5. **More languages:** German, Spanish, Portuguese, Polish. A .po file, no code.

The rest is in [ROADMAP.md](../ROADMAP.md). What only film studios and teams need stands under "After 1.0" there. Smaller things for one or two evenings are in [issue 4](https://github.com/rustcut/rustcut/issues/4).

## Right after 0.5.0-beta.1: several crates

Every change builds all of 176,000 lines again, 19 s on the busy machine, 60 to 70 from nothing. Counted on 1 January 2027: model, media, audio, plugins, fetch, update, opens, lang and lock (75,000 lines) use nothing of ui, render, export and the rest (100,000). That seam is free, cut there first and measure. Then render and export away from ui: render asks export twice, export asks render once, capture asks export once. In the way: helpers under `#[cfg(test)]` are not seen from another crate, and `t!` names `$crate`. Not while branches are open, it changes the paths in nearly every file.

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

[START.md](START.md) for building, [LEAD.md](LEAD.md) for merging and releasing. After one changed line the tests are built in 13 seconds. `tools/try-linux.sh` and `tools/try-windows.sh` run everything at GitHub, `tools/shot.sh` opens the window and presses buttons by their names. The file version is 22, the next thing an older rustcut can not read takes 23, in the order of the releases (17 and 18 were never used).

Only the owner can sign a release. Everything else can be done by anybody with a pull request.
