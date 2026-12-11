- Updating the system is guarded against being cut off. The device is kept from
  shutting down, sleeping or closing its lid into sleep while anything is installed.
  An update is not begun on a low battery, with too little room left, or while another
  updater is at work, and nothing is installed by itself on the battery. The updater
  carries on if Crumpet Store is closed or stops, and Cancel no longer stops the
  system's package manager half way.
- An update that was cut off (the power went) is noticed the next time: the system's
  page says so and offers Repair. Failures the updater explained itself (locked, no
  room, no network) are told in words.
- A whole-image system (Fedora Kinoite, Silverblue) that comes back from a restart
  without the update is told so, with the system's own reason, where it used to be
  asked to restart again and again. A move to a new release of such a system is never
  begun by "Update automatically".
- A newer Crumpet Store that was damaged as it was saved, or that does not start, is no
  longer handed over to: the copy that works keeps running.
- On Arch, one package is not installed while the system has updates its package lists
  already know of, which could break others; it says to update the system first.
