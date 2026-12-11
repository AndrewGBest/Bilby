# What Crumpet Store keeps on the web

Crumpet Store needs no server of its own to work. This folder is the one thing it keeps on
the web: plain files, published as they are by `.github/workflows/pages.yml` to
<https://oncrumpet.github.io/Crumpet-Store/>.

- `signin/`: the page a phone opens, from a code on a TV's screen, to sign in to a
  store for that TV. It is static, receives nothing, and stores nothing: what the TV
  needs comes after the `#` of the page's address, which a browser sends to no
  server. `seal.js` is all it does and is short enough to read;
  `sealed.rs` in Crumpet Fetch's accounts crate (`crates/accounts/src/sealed.rs`
  there) says why it is safe and what that rests on. `check.mjs` is its test, which
  CI runs with Node.
