# Packs for rustcut

Templates, effects, transitions, animations, text styles, looks, LUTs, stickers and sounds that people share for [rustcut](https://github.com/rustcut/rustcut). They are free, for everybody, also in videos that earn money. In rustcut they are in the library under **From others**.

## Share something

1. Make a folder in `packs/`, with small letters, figures and `-` for its name: `packs/anna-old-tv`.
2. Put your files into it, named the same way, and a `pack.json`:

```json
{
  "name": "Old TV",
  "by": "Anna",
  "licence": "CC0-1.0",
  "about": "A screen from 1985, and the click when it goes off",
  "items": [
    { "kind": "effect", "name": "Old screen", "file": "old-screen.wgsl", "picture": "old-screen.png", "words": "scanlines retro" },
    { "kind": "sound", "name": "Screen off", "file": "screen-off.ogg", "licence": "CC-BY-4.0" }
  ]
}
```

3. `python3 check.py` says what is wrong. Then open a pull request.

`by` and `licence` count for all items, one item can have its own. `words` is what else people may search for. `picture` is a PNG up to 640 x 640 and 512 KB, 480 x 270 is good. Only sounds can be without one.

| `kind` | File | Up to | Licence | Where it comes from in rustcut |
|---|---|---|---|---|
| `template` | `.rustcut-template` | 50 MB | CC0-1.0 | File, Save as a template, then its three dots |
| `effect`, `transition` | `.wgsl` | 64 KB | CC0-1.0, MIT | [How to write one](https://github.com/rustcut/rustcut/blob/main/docs/EFFECTS.md) |
| `animation`, `text`, `look` | `.json` | 1 MB | CC0-1.0 | saved in the details of a clip, then its three dots, Save as a file to share |
| `lut` | `.cube` | 10 MB, 65 steps | CC0-1.0 | |
| `sticker` | `.png`, `.webp`, `.gif`. Moving ones as APNG or GIF | 5 MB, 2048 x 2048 | CC0-1.0, CC-BY-4.0, CC-BY-3.0 | |
| `sound` | `.ogg`, `.mp3`, `.wav`, `.flac` | 20 MB | CC0-1.0, CC-BY-4.0, CC-BY-3.0 | |

A pack has up to 200 items and 100 MB.

## Rules

- **It is yours to give.** You made it, or its author gave it away under one of the licences above and is named in `by`. No sounds, pictures, letters or characters out of films, games, songs or other programs, also not "a bit changed".
- **It may be in videos that earn money.** That is why there is no "non-commercial", no "no derivatives" and no "share alike".
- **CC0 where nobody could be named.** rustcut reminds people of the author of a sticker or a sound. An effect, a LUT or an animation is not a file in the video any more, so nobody would know. You are named in the library all the same.
- **In a template** everything has to follow these rules too: music, pictures, the lot. Sounds from Freesound in it keep their credit.
- Nothing that hurts people: no hate, nothing sexual, no faces of people who have not agreed.
- Names say what it is, in English, up to 40 letters. No advertising, no links.

The `id` in an effect begins with your name, `anna-old-screen`, and never changes. Whoever has your thing gets an offer when its file changes. Another file name is another thing.

## What happens with it

`check.py` looks at every file as closely as rustcut does, without running anything: kind, size, licence, names, the insides of effects, tables and templates. A person looks at the rest and tries it. Once it is merged the website of this repository has it, with a list of the size and the SHA-256 of every file. rustcut only takes files that are exactly as the list says, and only from there. An effect is a small program for the graphics card, so rustcut asks before it takes one and tries it first in a program of its own.

**Something in here is yours, or is wrong?** Open an issue. We take it out first and talk then.

## For those who look after it

- Settings, Pages, Source: **GitHub Actions**. Then `check.yml` publishes `main` to rustcut.github.io/packs.
- Settings, Actions, "Require approval for all outside collaborators". The check of a pull request runs the script of `main`, never the one in the pull request, and has no rights but reading.
- Look at the pictures and listen to the sounds. Search for the name and for a part of the file: is it really theirs? Read effects, they are short. Open templates in rustcut.
