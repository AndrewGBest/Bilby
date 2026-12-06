// What Bilby's sign-in page does, all of it. Kept short so that it can be read.
//
// The address this page was opened with ends in "#to=…&k=…&s=…&l=…", put there by
// the Bilby on the TV and shown as a QR code. A browser keeps what comes after "#"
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
  const four = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/.exec(host);
  if (four) {
    const [a, b] = [Number(four[1]), Number(four[2])];
    if (four.slice(1).some((part) => Number(part) > 255)) return false;
    return (
      a === 10 ||
      (a === 172 && b >= 16 && b <= 31) ||
      (a === 192 && b === 168) ||
      (a === 169 && b === 254) ||
      (a === 100 && b >= 64 && b <= 127)
    );
  }
  // The newer kind of address, in brackets: only the ranges kept for home networks.
  return /^\[(f[cd][0-9a-f]{2}|fe[89ab][0-9a-f]):[0-9a-f:]+\]$/.test(host);
}

// What came after "#", checked: where to send, the key, which sign-in, which language.
function asked(hash) {
  const said = new URLSearchParams(hash.replace(/^#/, ''));
  const to = said.get('to') || '';
  const parts = /^(.+):(\d{2,5})\/([0-9a-f]{32})$/.exec(to);
  const key = fromLetters(said.get('k') || '');
  if (!parts || !onHomeNetwork(parts[1]) || Number(parts[2]) > 65535) return null;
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
