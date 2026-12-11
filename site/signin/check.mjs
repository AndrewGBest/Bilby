// A check of seal.js that anyone can run: `node site/signin/check.mjs`. It holds the
// addresses the page must take and the ones it must refuse (among them the ways a
// public address can be dressed up as a home one), and that sealing has not changed.
import { createRequire } from 'node:module';
import { readFileSync } from 'node:fs';
const s = createRequire(import.meta.url)('./seal.js');

const key = 'q6urq6urq6urq6urq6urq6urq6urq6urq6urq6urq6s';
const secret = '0f'.repeat(16);
const taken = (to) => !!s.asked(`#to=${to}&k=${key}&s=gog`);
const home = ['192.168.1.20:41234', '10.0.0.5:80', '172.20.3.4:8080', '[fd12:3456::1]:5000'];
const not = [
  // A browser reads a number with a zero in front as octal: these are public addresses.
  '010.1.2.3:80', '172.016.0.1:80', '100.064.0.1:80', '192.168.01.1:80', '0x0a.0.0.1:80',
  // Someone else's network, a name that only begins like an address, a name before an @.
  // What a device gives itself with no network, where other things live too.
  '169.254.1.2:5000', '169.254.169.254:80', '[fe80::1]:5000',
  '100.100.1.1:80', '8.8.8.8:80', '127.0.0.1:80', '[2001:db8::1]:80', '192.168.1.1.evil.com:80', 'user@192.168.1.1:80',
  '10.0.0.1%2e:80', '10.0.0.1 :80', '192.168.1.1:080', '192.168.1.1:99999',
  // An address written as one number, or with parts left out, or a dot after it.
  '3232235777:80', '0xC0A80101:80', '10.1:80', '192.168.1:80', '10.0.0.1.:80',
  // Digits and dots that only look like them.
  '\uff11\uff10.0.0.1:80', '10\u30020\u30020\u30021:80',
  // The newer kind of address carrying an older one, a zone, a range no longer kept, capitals.
  '[::ffff:8.8.8.8]:80', '[fd00::8.8.8.8]:80', '[fe80::1%25eth0]:80', '[fec0::1]:80', '[FD00::1]:80',
  // What a browser would drop or read as something else.
  '10.0.0.1\t:80', '10.0.0.1\\@evil.com:80', 'evil.com#10.0.0.1:80',
];
let wrong = 0;
for (const to of home) if (!taken(`${to}/${secret}`)) wrong += console.log('wrongly refused:', to) || 1;
for (const to of not) if (taken(`${to}/${secret}`)) wrong += console.log('WRONGLY TAKEN:', to) || 1;
for (const to of [`10.0.0.1:80/x@evil.com/${secret}`, `10.0.0.1:80/${secret}?x`, `10.0.0.1:80/short`]) if (taken(to)) wrong += console.log('WRONGLY TAKEN:', to) || 1;
// Said twice: the first is the one that counts, and a public one is refused wherever it stands.
const twice = (first, second) => s.asked(`#to=${first}:80/${secret}&to=${second}:80/${secret}&k=${key}&s=gog`);
if (twice('8.8.8.8', '10.0.0.1') || twice('10.0.0.1', '8.8.8.8')?.to !== `10.0.0.1:80/${secret}`) wrong += console.log('two addresses were not read as they should be') || 1;
// A line end after the secret, and a language that is no language.
if (taken(`10.0.0.1:80/${secret}%0a`)) wrong += console.log('WRONGLY TAKEN: a line end after the secret') || 1;
for (const language of ['__proto__', 'constructor']) {
  const want = s.asked(`#to=10.0.0.5:80/${secret}&k=${key}&s=gog&l=${language}`);
  if (!want || want.language.length > 2) wrong += console.log('an odd language was not cut short') || 1;
}
if (s.asked(`#to=10.0.0.5:80/${secret}&k=short&s=gog`) || s.asked(`#to=10.0.0.5:80/${secret}&k=${key}&s=steam`)) wrong += console.log('a bad key or sign-in was taken') || 1;

// The same key, nonce and words must always seal to the same thing: vector.json holds
// one such sealing, and Crumpet Store's own test opens it.
const vector = JSON.parse(readFileSync(new URL('./vector.json', import.meta.url), 'utf8'));
const sealed = await s.seal(s.fromLetters(vector.key), vector.words, s.fromLetters(vector.nonce));
if (sealed !== vector.sealed) wrong += console.log('sealing has changed') || 1;
if (s.codeIn('https://embed.gog.com/on_login_success?origin=client&code=Abc_123-xyz') !== 'Abc_123-xyz' || s.codeIn('hello there')) wrong += console.log('the code is not found as it should be') || 1;

console.log(wrong ? `${wrong} wrong` : 'seal.js does what it should');
process.exit(wrong ? 1 : 0);
