# Gamepads, MIDI controllers, jog wheels and a Stream Deck

Plug it in and open **Settings, Gamepads and MIDI**: it stands there with its name, and what you move on it lights up. Click **Learn** beside what you want, then press the button or move the knob. That is all. Assignments go along when you export your settings.

Devices only do something while rustcut is the window in front, so a gamepad you use in a game never touches your project. Nothing happens behind a question or in the settings, and no button cuts while you write a text. Buttons that play still work then, for a pedal.

## Gamepad

Works at once, every make is the same:

| | Xbox | PlayStation | |
|---|---|---|---|
| lower | A | Cross | play, pause |
| right | B | Circle | undo |
| left | X | Square | split |
| upper | Y | Triangle | marker |
| shoulders | LB, RB | L1, R1 | cut away what is before or after the playhead |
| triggers | LT, RT | L2, R2 | previous, next cut |
| D-pad | | | one frame, up and down one second |
| left stick | | | through the video, the further the faster |
| right stick | | | zoom |
| | View, Menu | Share, Options | redo, fullscreen |

On Windows pads that are neither from Microsoft nor Sony may have their buttons in another order. Learn them once.

## MIDI

Nothing is set from the start, every controller is different. Faders and knobs can turn the playhead, the speed, the zoom, the master, the first eight faders of the mixer, and the value you clicked last in the details. Pads, keys and buttons give commands.

- **A fader does not make a value jump.** When it stands elsewhere, a small bar shows both, and it takes hold when it comes past the value.
- **One turn is one undo,** however long it was.
- Endless knobs are recognised while you learn them, when you turn them to the right. If one behaves strangely, click its name: there you can say what it is, turn it around and change its speed.
- Motors and lights on controllers are not driven.
- rustcut takes MIDI devices only when you have set something on one, or while that page is open, and gives them back whenever you go to another window. On Windows only one program at a time can use a MIDI device.

## Jog wheel

ShuttleXpress and ShuttlePRO work at once on Windows and Linux: the wheel goes frame by frame, the ring plays from a tenth to eight times the speed in both directions, and the five buttons are previous cut, split, play, undo, next cut. If the program of the maker runs too, take rustcut out of it, or both will react.

On a Mac use the program of the maker and let it press keys, as below. On Linux the system only lets the administrator read such devices. The `.deb` brings a rule that changes this for the ShuttleXpress, the ShuttlePRO and the PowerMate and nothing else, plug the wheel in again after installing. Without the `.deb` the page in the settings has a command that does the same.

## Stream Deck, and everything else with a program of its own

Let the program of the device press keys: every command of rustcut can have a shortcut (Settings, Shortcuts). On a Stream Deck that is the action **Hotkey**, its dials can press one key for each direction. The keys F13 to F24 are on no keyboard, so they never collide with anything. This works with every program of that kind, also those for Linux, and for macro pads and foot switches.

Grading panels and pen tablets have nothing special yet.
