<p align="center">
  <img src="assets/readme/logo.svg" alt="ORB-338X" width="402">
</p>

<div align="center">

# ORB-338X

</div>

<p align="center">
  <a href="https://github.com/lovkov-ops/ORB-338X/releases"><b>Download</b></a> ·
  <a href="assets/readme/screenshot.png"><b>Screenshot</b></a> ·
  <a href="https://github.com/pingw33n/rb-songs"><b>Song collection</b></a> ·
  <a href="https://github.com/pingw33n/rb-mods"><b>Mod collection</b></a>
</p>

ORB-338X is a reimplementation of [ReBirth RB-338](https://en.wikipedia.org/wiki/ReBirth_RB-338),
the 1997 software synth of two TB-303 bass lines, a TR-808 and a TR-909, for today's macOS, Linux
and Windows.

ORB-338X is a fork of [OpenRB-338](https://github.com/pingw33n/OpenRB-338) by pingw33n, with
extra features for the two bass synths. Everything the original does, it does too.

## New in ORB-338X

- **A new name, logo and icon:** ORB-338X (formerly OpenRB-338x). At start the logo's letters
  come in one by one, then its subtitle, then the icon with a soft flash, as long as the
  startup sound. Settings carry over from the old name on the first start.
- **GENERATE menu** on each bass synth (the RNDM button in the step editor):
  - **SCALE AND KEY:** 37 scales and every key. The keys of the chosen scale glow green, and
    the second synth is offered only the scales that fit the first one.
  - **GENERATE:** writes a new pattern in the scale: any of down, up, accent, slide and note
    (with rests).
  - **ALTER:** changes the pattern that is there instead of starting over.
  - **SHIFT:** shifts the pattern by -2, -1, a random amount, +1 or +2 steps.
  - **RESET:** puts the menu back as it starts (the pattern stays); **UNDO** and **REDO** step
    through the menu's changes of the pattern.
  - Gray, white and green show what can be chosen next, what can, and what is chosen or done.
- **An LFO on CUTOFF, RESO, ENV MOD, DECAY and ACCENT,** in a row under each knob: RATE and
  AMOUNT knobs, a note button that ties the rate to the song's tempo, and a wave button that
  flips between a sine and a random sine. The knob's arc shows the moving value.
- **Step LEDs:** 16 LEDs in the step editor choose the step to edit (green); the steps of the
  pattern's length are lit red, and the step that plays flashes yellow.
- **The waveform as two pictures** (saw and square) to click, under TUNE, now a large knob
  like the others.
- **Hear the note in pitch mode:** while the song is stopped, a key pressed in pitch mode plays
  its note with the synth's current sound.
- **Cutting, a second sound for the 303s** next to ReBirth 2.0 (Options menu): a light model of
  the TB-303 around a four-stage diode ladder filter (some 3% of a core per 303), tuned by
  measurement. The demo song and a new song start on it. Kept in `.rbsx` songs (an `.rbs` opens on
  ReBirth 2.0, an older ORB-338X plays Screaming); `orb render --cutting` renders with it.
- **Screaming, a third sound:** a model of the TB-303's circuit (ladder filter, accent circuit,
  VCA), fitted by measurement to an analog-modelled 303 and then by ear; the "Analog 303" of
  earlier versions. Kept in `.rbsx` songs; `orb render --screaming` renders with it.
- **No Vintage sound:** the original's second 303 sound is left out; a song that asks for it plays
  ReBirth 2.0's (an `.rbs` saved again still asks for it, for the original).
- **A demo song at the start:** without a song asked for, the app opens a demo song with the
  Cutting sound as an Untitled song. Options > Load DEMO Pattern at Startup turns it off (on by
  default); File > New still gives the empty song.
- **`.rbsx` songs:** a ReBirth song plus the GENERATE, LFO, FLIP and effects settings. Plain `.rbs` songs still
  open and save as before; Save As has a button for each format.
- **The Inter typeface** for the panel's labels, the logo and the windows, and this fork's own
  startup sound.
- **The drum machines as loud as the 303s** in a new song at its default values (808 +5 dB,
  909 +3.2 dB, as heard), in the app, its export and `orb render` (`orb render --original`
  keeps the original's sound bit for bit). A click on a drum's name over the steps plays it.
- **SOLO and MUTE** on every mixer channel (several at a time; a double click on a lit one
  turns all of its kind off), kept in `.rbsx` songs; the channel's LED shows when it sounds.
- **One set of settings for pattern and song mode:** knobs, faders and DIST/PCF/COMP stay as
  they are when the mode changes (the original keeps a set for each); changes recorded in
  song mode still play.
- **Copy, Cut and Paste of a pattern:** Cmd+C, Cmd+X and Cmd+V on macOS (Ctrl on Windows and
  Linux) work on the selected pattern of the row with the focus, with its steps, length and
  shuffle. The Edit menu and a right click on the lit pattern button have them too. A 303's
  pattern pastes into either 303.
- **An effects rack of four slots:** each slot's menu puts any of RVRB, DELAY, DIST, PCF, CHO,
  FLA, PHA, SHIFT, GLTCH and COMP in it (two of the same at most, one SHIFT), and
  each mixer channel's knobs follow the slots. New in it: a reverb, a chorus, a flanger and a
  phaser; a pitch shifter (SHIFT); a glitch effect (GLTCH) with up to four bars of steps of its
  own that repeat or gate the sound in time with the song; seven more DIST kinds (OD, FUZZ,
  RECT, BIT, WF, SIN, AMP) picked by its lamps; TAPE on the delay (wow, flutter and darker
  repeats) and OTT on the COMP (a multiband compressor that lifts the quiet parts too).
- **The mixer and the master:** an EQ (HI, MID, LO) on every channel, and a LIMIT key with its
  AMT knob on the master.
- **FLIP on the 808 and the 909:** the drum machine's other face, with a PAN knob and four
  effects lamps for every sound, one per slot and named after its effect. A lit lamp sends the
  sound through that slot; a double click sets that lamp of every sound. With every lamp lit
  and the pans in the middle the sound is the original's. A **KIT menu** gives one drum
  machine a kit of its own.

## Features

- **Sounds exactly like the original.** The audio engine was rebuilt from ReBirth 2.01 to the
  bit. A song's exported loop equals the original's "Export Loop as Audio File" byte for byte. This
  is tested on 1,268 songs of the song collection, 531 of them on 43 third-party mods, and on a
  175-render reference corpus.
- **The whole machine on screen:** the two 303s, the 808 and the 909, the mixer, the delay,
  distortion, PCF and compressor, with pattern and song mode, the loop, shuffle and recording.
- **A scalable vector-graphics panel** that stays sharp at any window size and pixel density.
- **Songs:** opens ReBirth 2.x songs (`.rbs`, RBS 4.0 to 4.2) and ReBirth 1.x songs, and saves
  RBS 4.2 files that the original opens. File > Info shows and edits the song's title, text, web
  page and copyright.
- **Mods:** plays the drum samples of ReBirth mods (`.rbm`), chosen per song, with the mod's
  startup sound. The standard kit is built in, so no file of the original is needed.
- **Audio export** of the loop to WAV, FLAC or Ogg Vorbis.
- **Plays from the computer keyboard:** program the synths and select patterns without a mouse
  (Help > Keyboard Shortcuts).
- **`orb`, a command-line tool,** to work with songs and mods from the terminal:
  - `orb render`: render a song's loop to WAV, FLAC or Ogg, far faster than real time (a
    five-minute song takes about a second and a half);
  - `orb play`: play a song without the UI;
  - `orb info`: print a song's facts (format, title, mod, tempo, loop), also as JSON;
  - `orb mod`: recrypt mods, and unpack a mod to a folder or pack one from it.
- **Packages** for macOS (Apple silicon and Intel), Windows (x64 and ARM64) and Linux (x86_64 and
  ARM64).

## Not implemented

- MIDI, VST and ReWire. ORB-338X is a standalone application only, with no MIDI input or sync.
- Mod themes: a mod changes the drum sounds, not the look of the panel.
- The original's other Edit menu functions on patterns (clear, shift and the like), and undo.
- The original's preferences and its Windows menu.
- Export to AIFF (use WAV, FLAC or Ogg).

## Quick start

1. **Download** the package for your system and CPU from
   [Releases](https://github.com/lovkov-ops/ORB-338X/releases):

   | System | File |
   |---|---|
   | macOS, Apple silicon | `ORB-338X-install-macOS-AppleSilicon.dmg` |
   | macOS, Intel | `ORB-338X-install-macOS-Intel.dmg` |
   | Windows, x64 | `ORB-338X-install-Windows-x64.exe` |
   | Windows, ARM64 | `ORB-338X-install-Windows-ARM64.exe` |
   | Linux, x86_64 | `ORB-338X-Linux-x86_64.AppImage` |
   | Linux, ARM64 | `ORB-338X-Linux-ARM64.AppImage` |

   Plain archives (`.tar.gz`, or `.zip` on Windows) with the two binaries are there too.

2. **Install it.**
   - macOS: open the `.dmg` and drag ORB-338X to Applications.
   - Windows: run the installer. It can add `orb` to the PATH.
   - Linux: make the AppImage executable (`chmod +x ORB-338X-Linux-*.AppImage`).

3. **Optionally, get songs and mods:** download the
   [song collection](https://github.com/pingw33n/rb-songs) and the
   [mod collection](https://github.com/pingw33n/rb-mods), and unpack them anywhere.

4. **Run ORB-338X.** The binaries are not signed, so the first start needs your permission:
   - **macOS:** the first launch is refused. Open System Settings > Privacy & Security, click
     "Open Anyway" next to ORB-338X, and confirm. On macOS 14 and older, right-click the app >
     Open > Open works too. Or, in Terminal: `xattr -dr com.apple.quarantine
     /Applications/ORB-338X.app`.
   - **Windows:** SmartScreen says "Windows protected your PC". Click "More info", then
     "Run anyway".
   - **Linux:** nothing more. If the AppImage does not start because FUSE is missing, install
     `libfuse2` or run it with `--appimage-extract-and-run`.

5. **Point it at your songs and mods.**
   - **Songs:** File > Open... opens the file browser. Go to the folder of your songs and click
     "Use as songs folder", so the browser starts there next time. Then open a song (`.rbs`).
   - **Mods:** Mods > Choose file... opens the browser on mods. Go to your mods folder and click
     "Use as mods folder". The Mods menu then lists every mod in it, and a song finds its mod
     there by name. Mods must be recrypted to load (see below); the mods of the mod collection
     already are.

6. **Play:** press Play, or Space.

## Making mods work in ORB-338X

The mods of the [mod collection](https://github.com/pingw33n/rb-mods) already work: open them
as they are.

Other mods need one step first. A ReBirth mod's samples are encrypted with a key that ReBirth
reads from `RB20FUL.DAT`, a file on the ReBirth CD. Instead of making you keep that file around,
ORB-338X carries the small part of the key that mods use, and needs mods re-encrypted with that
part. `orb mod recrypt` does this:

```sh
# one mod
orb mod recrypt --rb20ful RB20FUL.DAT MyMod.rbm -o MyMod-recrypted.rbm

# every mod of a folder, into another folder
orb mod recrypt --rb20ful RB20FUL.DAT ~/Mods -o ~/Mods-recrypted

# the key read straight from the ReBirth CD image
orb mod recrypt --iso "ReBirth.iso" ~/Mods -o ~/Mods-recrypted
```

Recrypting changes nothing else in the mod: its samples, panel pictures and text stay as they
were. The recrypted file is still a complete mod, and the original ReBirth opens it as before.
`RB20FUL.DAT` must be the one of the 2001 reissue CD (its checksum is checked). A mod that is
already recrypted is only checked and copied.

## Building

See [docs/building.md](docs/building.md).

## License

ORB-338X is free software under the [GNU General Public License v3.0](LICENSE) (GPL-3.0-only).
Copyright (C) 2026 the OpenRB-338 authors.

TB-303 is a trademark of Roland Corporation.

ReBirth RB-338 is a trademark of Propellerhead Software (now Reason Studios). ORB-338X is not
affiliated with or endorsed by them. The built-in standard kit (`assets/Standard.rbm`) holds
ReBirth's own drum samples and panel pictures. See [assets/README.md](assets/README.md).
