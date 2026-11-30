# Run recipes

On Linux, Bilby sets a Windows program up to run through Proton
(`crates/core/src/winrun.rs` says how). Many run as they come. Some need more: a newer
build of Proton, a library of Microsoft's put in first, one of their own switched
off, a setting written before the program first starts. A **run recipe** is that
knowledge written down once, so that everybody's install does it.

They are shared in [bilby-run-recipes](https://github.com/AndrewGBest/bilby-run-recipes),
whose README holds the whole format and what is accepted. This page says how Bilby
uses them. Recipes that say where to *download* an app from are a different thing:
[RECIPES.md](RECIPES.md).

## What happens at an install

When a Windows installer is about to be run, Bilby looks for a run recipe for it, by
the installer's file name or the address it was fetched from:

1. the person's own, in `~/.config/bilby/run-recipes/<id>.json`;
2. the shared list, as published;
3. the list this version of Bilby came with, where the shared one cannot be fetched.

With a recipe, in this order:

- what it sets (the game's id for Proton's shared fixes, library overrides,
  settings, its choice of Proton) is written to `recipe` beside the program, which
  the program's launcher reads each time it starts, **before** the person's own
  choices: what they chose in Settings always wins;
- its files are written inside the program's Windows;
- its `winetricks` pieces are put in (`umu-run winetricks …`);
- the installer is run, told what the recipe says to tell it;
- the program the recipe names is what the launcher starts, where it is there.

Without one, everything is as before.

## What a recipe cannot do

It says what, never how. There is no field for a command. `environment` takes only
settings of Proton, Wine and the graphics layers by name (`PROTON_`, `DXVK_`,
`VKD3D_`, `WINE_`, `STAGING_`, `SDL_`, `MESA_`, `RADV_`, `__GL_`), and never the
ones Bilby sets itself (`WINEPREFIX`, `PROTONPATH`, …). `winetricks` takes names of
pieces only. Files and the program lie under `drive_c/` of the program's own folder,
checked when the recipe is read and again when the file is written. A word the
format does not know makes the file no recipe at all.

## What other launchers know

- **umu-database** (Open Wine Components) is what `umu-run`, Lutris and Heroic share:
  it maps a game at a store to the id that umu-protonfixes knows it by. A recipe's
  `umu` field names that id, and Proton then applies those fixes by itself. Without
  a recipe Bilby runs a program as `umu-default`: no game-specific fixes.
- **Lutris** publishes its install scripts (`lutris.net/api/installers/<name>`).
  They can run any command, so Bilby never follows one. `bilby-cli run-recipe
  from-lutris <name>` drafts a run recipe from one: what a recipe can say is taken
  over, and everything else is listed apart for whoever writes the recipe to weigh.
- **Heroic** keeps a small list of fixes of its own, under no stated licence, and
  says umu covers most of it. Bilby does not read it.

## The command-line program

```text
bilby-cli run-recipe check <file>...          form, and what an install would do
bilby-cli run-recipe index <folder> [file]    the one list that is published
bilby-cli run-recipe from-lutris <name> [n]   a draft from Lutris's nth script
```

## What has and has not been tried

[An install following a recipe was run for real here: Ubisoft Connect on Arch Linux
with UMU-Proton 11, where winetricks put in both pieces, the settings file was
written and the launcher was pointed at the program the recipe names. The program
was not seen starting: the machine it was run on has no graphics card. The `umu` id
and `proton: ge` were run against a stand-in for `umu-run` only.]
