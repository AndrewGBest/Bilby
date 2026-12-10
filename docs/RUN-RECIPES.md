# Run recipes

On Linux, Crumpet Store sets a Windows program up to run through Proton
(`crates/core/src/winrun.rs` says how). Many run as they come. Some need more: a newer
build of Proton, a library of Microsoft's put in first, one of their own switched
off, a setting written before the program first starts. A **run recipe** is that
knowledge written down once, so that everybody's install does it.

They are shared in [fetch-run-recipes](https://github.com/OnCrumpet/fetch-run-recipes),
whose README holds the whole format and what is accepted. This page says how Crumpet Store
uses them. Recipes that say where to *download* an app from are a different thing:
[RECIPES.md](RECIPES.md).

## What happens at an install

When a Windows installer is about to be run, Crumpet Store looks for a run recipe for it, by
the installer's file name or the address it was fetched from:

1. the person's own, in `~/.config/crumpet/run-recipes/<id>.json`;
2. the shared list, as published;
3. the list this version of Crumpet Store came with, where the shared one cannot be fetched.

Several can fit. Which one is followed:

1. what the person chose on the program's page ("Set up with", which lists every
   recipe that fits and "No recipe" last);
2. else a recipe of their own;
3. else the one that enough people on the same kind of system say works
   (`runrecipe::Record::enough`: at least three, and three for every one against);
4. else none. A recipe without that weight is offered and never used unasked.

The weight is people's word. On the page of a program installed with a shared
recipe, Crumpet Store asks once "Did it work?", and files the answer for the person under
their GitHub name as a comment on the recipe's issue in the recipes' repository
(`report::Vote`). That repository counts the comments every hour and publishes the
counts beside the recipes. The first time, GitHub asks the person for leave to write
in their name; the code to type is shown in Crumpet Store.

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
ones Crumpet Store sets itself (`WINEPREFIX`, `PROTONPATH`, …). `winetricks` takes names of
pieces only. Files and the program lie under `drive_c/` of the program's own folder,
checked when the recipe is read and again when the file is written. A word the
format does not know makes the file no recipe at all.

## What other launchers know

- **umu-database** (Open Wine Components) is what `umu-run`, Lutris and Heroic share:
  it maps a game at a store to the id that umu-protonfixes knows it by. A recipe's
  `umu` field names that id, and Proton then applies those fixes by itself. Without
  a recipe Crumpet Store runs a program as `umu-default`: no game-specific fixes.
- **Lutris** publishes its install scripts (`lutris.net/api/installers/<name>`).
  They can run any command, so Crumpet Store never follows one. `crumpet-fetch run-recipe
  from-lutris <name>` drafts a run recipe from one: what a recipe can say is taken
  over, and everything else is listed apart for whoever writes the recipe to weigh.
- **Heroic** keeps a small list of fixes of its own, under no stated licence, and
  says umu covers most of it. Crumpet Store does not read it.

## The command-line program

```text
crumpet-fetch run-recipe check <file>...          form, and what an install would do
crumpet-fetch run-recipe index <folder> [file]    the one list that is published
crumpet-fetch run-recipe from-lutris <name> [n]   a draft from Lutris's nth script
```

## What has and has not been tried

[An install following a recipe was run for real here: Ubisoft Connect on Arch Linux
with UMU-Proton 11, where winetricks put in both pieces, the settings file was
written and the launcher was pointed at the program the recipe names. Choosing a
recipe and saying whether it worked were run in the real app against a made-up list
and a stand-in for GitHub: no real comment was posted, and the repository's counting
script was run on made-up comments only. The program
was not seen starting: the machine it was run on has no graphics card. The `umu` id
and `proton: ge` were run against a stand-in for `umu-run` only.]
