- App pictures are sharper: Bilby asks each store for its largest picture (GitHub's
  at 460 pixels rather than 128, Flathub's at 256, Google Play's at 512, Steam's
  616-pixel art rather than its 231-pixel search thumbnail), and a website's icon is
  also looked for in its manifest when the page does not name one. A picture shown
  large, such as a pick drawn as its icon or a big new version's banner, is made at
  the size it is drawn rather than enlarged from a small one. Pictures kept from
  before are fetched again once, at the new size.
