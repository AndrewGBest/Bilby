// What Crumpet Store's sign-in page does, all of it. Kept short so that it can be read.
//
// The address this page was opened with ends in "#to=…&k=…&s=…&l=…", put there by
// the Crumpet Store on the TV and shown as a QR code. A browser keeps what comes after "#"
// to itself: it is not sent to this page's server or to anyone. "k" is a key only
// that TV has; "to" is the TV's own address on the home network.
//
// The page takes the one-time code a store's sign-in ends with, seals it with the
// key (AES-256-GCM, done by the browser itself), and sends the browser on to the TV
// with the sealed code. Nothing is sent anywhere else, nothing is stored, and
// without the key the sealed code is of no use to anyone who sees it go by.

'use strict';

// Bytes as letters a web address can carry ("base64url", without padding), and back.
function toLetters(bytes) {
  let text = '';
  for (const byte of bytes) text += String.fromCharCode(byte);
  return btoa(text).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

function fromLetters(text) {
  if (!/^[A-Za-z0-9_-]*$/.test(text)) return null;
  try {
    const plain = atob(text.replace(/-/g, '+').replace(/_/g, '/'));
    return Uint8Array.from(plain, (letter) => letter.charCodeAt(0));
  } catch {
    return null;
  }
}

// Is this an address on a home network, as the TV writes its own? Only such an
// address is ever sent on to: this page is not a way to send a browser anywhere else.
function onHomeNetwork(host) {
  // Four plain numbers, none written with a zero in front: a browser reads "010" as
  // eight (it takes a leading zero for octal), so "010.1.2.3" would look like a
  // home address here and be a public one to the browser.
  const part = '(0|[1-9]\\d{0,2})';
  const four = new RegExp(`^${part}\\.${part}\\.${part}\\.${part}$`).exec(host);
  if (four) {
    const [a, b] = [Number(four[1]), Number(four[2])];
    if (four.slice(1).some((number) => Number(number) > 255)) return false;
    // The ranges kept for networks at home. (Not the range carriers share among
    // customers: an address there is somebody else's network. And not the one a
    // device gives itself when nothing hands it an address: a TV with only that is
    // not on a network a phone can reach it over, and elsewhere that range holds
    // things a sign-in must never be sent to.)
    return a === 10 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168);
  }
  // The newer kind of address, in brackets: only the range kept for home networks.
  return /^\[f[cd][0-9a-f]{2}:[0-9a-f:]+\]$/.test(host);
}

// What came after "#", checked: where to send, the key, which sign-in, which language.
function asked(hash) {
  const said = new URLSearchParams(hash.replace(/^#/, ''));
  const to = said.get('to') || '';
  const parts = /^(.+):([1-9]\d{1,4})\/([0-9a-f]{32})$/.exec(to);
  const key = fromLetters(said.get('k') || '');
  if (!parts || !onHomeNetwork(parts[1]) || Number(parts[2]) > 65535) return null;
  // And the browser must read that address exactly as it was just read here: where
  // it would be sent is asked of the browser itself, and must be the same place.
  try {
    const where = new URL(onward(to, ''));
    if (where.protocol !== 'http:' || where.hostname !== parts[1] || (where.port || '80') !== String(Number(parts[2]))) return null;
    if (where.username || where.password || where.pathname !== `/${parts[3]}`) return null;
  } catch {
    return null;
  }
  if (!key || key.length !== 32) return null;
  if (said.get('s') !== 'gog') return null;
  return { to, key, what: 'gog', language: (said.get('l') || 'en').slice(0, 2) };
}

// The one-time code in what the person pasted: the address GOG's sign-in ended at
// (it has "code=" in it), or the code by itself.
function codeIn(pasted) {
  const text = pasted.trim();
  const inAddress = /[?&]code=([A-Za-z0-9_-]{8,400})(?:[&#]|$)/.exec(text);
  if (inAddress) return inAddress[1];
  return /^[A-Za-z0-9_-]{8,400}$/.test(text) ? text : null;
}

// Seal words with the TV's key. What comes back is 12 random bytes (never used
// twice with one key) and then the sealed words, as letters.
async function seal(keyBytes, words, nonce) {
  const key = await crypto.subtle.importKey('raw', keyBytes, 'AES-GCM', false, ['encrypt']);
  const iv = nonce || crypto.getRandomValues(new Uint8Array(12));
  const sealed = new Uint8Array(await crypto.subtle.encrypt({ name: 'AES-GCM', iv }, key, new TextEncoder().encode(words)));
  const sent = new Uint8Array(iv.length + sealed.length);
  sent.set(iv);
  sent.set(sealed, iv.length);
  return toLetters(sent);
}

// Where the browser is sent with the sealed code: the TV, and nowhere else.
function onward(to, sealed) {
  return `http://${to}?d=${sealed}`;
}

if (typeof module !== 'undefined') module.exports = { toLetters, fromLetters, onHomeNetwork, asked, codeIn, seal, onward };
