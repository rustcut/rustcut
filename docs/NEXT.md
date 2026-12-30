# Where to go on

Written on 27 December 2026, when work paused, and brought up to 0.4.0-beta.5 on 30 December. Nothing is half built: every branch is merged. Whoever goes on begins here.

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
| Several cameras, voice recording, beats | Real cameras, microphones and songs |

## Then, in this order

1. **It runs on more computers:** Intel graphics, laptops without a graphics card, 8 GB of memory. Lower the preview by itself when it can not keep up.
2. **Short videos and gameplay:** show key presses and zoom on clicks in a recording, safe zones for TikTok, Reels and Shorts, a beep over bad words, find highlights.
3. **Text:** several styles in one text, more than one outline and shadow, text on a curve, caption styles one can save.
4. **Handing it out:** an installer that Windows does not warn about, crash reports one reads first, files built at GitHub.
5. **More languages:** German, Spanish, Portuguese, Polish. A .po file, no code.

The rest is in [ROADMAP.md](../ROADMAP.md). What only film studios and teams need stands under "After 1.0" there. Smaller things for one or two evenings are in [issue 4](https://github.com/rustcut/rustcut/issues/4).

## Known and left

- Overlapping cuts in the text that are taken back in a mixed order can leave a picture or a caption a little beside its place. Film and voices never. Undo is exact.
- Words cut on a track that is locked when they come back are only recovered with undo.
- Captions made while two people talk mix their words.
- Keys pressed in a plugin's own window do not reach rustcut, and on Linux these windows need X11 or XWayland.
- Followers of a ticker with a gap go with one of its copies.
- A saved animation or set of effects does not bring its effect files along.
- Export in a thumbnail project makes a video of five seconds.
- `what_is_too_slow_is_off_while_playing_and_there_in_an_export` (plugins) goes by the clock and fails now and then on a busy machine at GitHub, on the Mac and once on Windows.
- In an MP4 with a variable frame rate, jumping to the last frame before a key frame can show the next one.
- A video is opened by ffmpeg with all rights of the user. A closed room for it is wanted before 1.0.

## How we work

[START.md](START.md) for building, [LEAD.md](LEAD.md) for merging and releasing. After one changed line the tests are built in 13 seconds. `tools/try-linux.sh` and `tools/try-windows.sh` run everything at GitHub, `tools/shot.sh` opens the window and presses buttons by their names. The file version is 13, the next thing an older rustcut can not read takes 14, in the order of the releases.

Only the owner can sign a release. Everything else can be done by anybody with a pull request.
