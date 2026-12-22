import assert from 'node:assert/strict';
import { test } from 'node:test';
import { cleanStyle } from '../src/css.js';

const MADE = 'data:image/png;base64,AAAA';
/// The style made anew, and the addresses that it asked for.
function read(css, sheets = {}) {
  const asked = [];
  const rules = {
    change: (address) => (asked.push(address), address.startsWith('#') ? address : MADE),
    open: (address) => (asked.push(`import ${address}`), sheets[address] === undefined ? null : { css: sheets[address], ...rules }),
  };
  return { css: cleanStyle(css, rules), asked };
}
const same = (css) => assert.equal(read(css).css, css);

test('a harmless style stays as it was', () => {
  same('a > b:hover, #x-1 .y::before { color: #fff; margin: -1.5em +2px calc(1px + 2%); content: "a b" }');
  same('@media (min-width:10px) and (400px<=width<=700px){.a\\:b{color:red!important}}'.replace('\\:', ''));
  same('@supports (display:grid){p{grid-area:1/2/3}}@layer a,b;@keyframes k{0%{top:0}to{top:1px}}:root{--x:{a:b};--y:var(--z,1px)}');
  same('p{background:url("#a") linear-gradient(red,blue);&:hover{color:blue}}');
  assert.equal(read('.sm\\:w-1\\/2{width:50%}').css, '.sm\\3a w-1\\2f 2{width:50%}'.replace('2{', '\\32 {').replace('-1', '-\\31 '));
});

test('every address is found, however it is spelt', () => {
  for (const url of ['url(x)', 'URL( x )', 'url("x")', "url( 'x' )", 'u\\72l(x)', 'u\\000072 l("x")', '\\u\\r\\l(x)', '\\55 rl(x)', 'url(\\78)', 'url("\\78 ")', 'url(x', 'url("x', 'src("x")', 'image-set("x" 1x)', 'image-set("x" 1x']) {
    const { css, asked } = read(`p{background:${url}}`.replace(/(url\(x|"x|1x)}$/, '$1'));
    assert.deepEqual(asked, ['x'], url);
    assert.ok(css.includes(`url("${MADE}")`), css);
  }
  assert.deepEqual(read('p{filter:url("data:image/svg+xml,\\3c svg/>#f")}').asked, ['data:image/svg+xml,<svg/>#f']);
});

test('an address can’t end its string or its tag', () => {
  assert.equal(cleanStyle(String.raw`a{b:url("\22),url(x")}`, { change: (address) => `#${address}`, open: () => null }), String.raw`a{b:url("#\22 ),url(x")}`);
  assert.doesNotMatch(read('p::after{content:"</style>"}</style><!-- x').css, /<[/!]/);
});

test('what could become an address later is taken out', () => {
  for (const css of ['p{background:image-set(var(--s) 1x)}', 'p{background:src(var(--s))}', 'p{background:image-set(attr(x) 1x)}', 'p{background:attr(x type(<url>))}', 'p{background:image-set(first-valid("http://x/") 1x)}', '@namespace "http://x/";', '@unknown "http://x/"{p{background:url(http://x/)}}']) {
    assert.doesNotMatch(read(css).css, /http|var|attr/, css);
  }
  assert.match(read('p::after{content:attr(title)}').css, /content:attr\(title\)/);
});

test('what is left out doesn’t let its neighbours grow together', () => {
  for (const css of ['p{background:u@x;rl("http://x/")}', 'p{background:u@x{}rl("http://x/")}', '@@x;import "http://x/";', 'p{background:u/**/rl("http://x/")}', 'p{background:\\\nurl(http://x/)}', '@import/**/ "http://x/";']) {
    assert.doesNotMatch(read(css).css, /url\("http|@import/, css);
  }
});

test('style sheets in a style sheet are put in, with their conditions', () => {
  const sheets = { 'a.css': '@import "b.css";p{color:red}', 'b.css': 'i{background:url(b.png)}' };
  assert.deepEqual(read('@charset "x";@import url(a.css);', sheets).asked, ['import a.css', 'import b.css', 'b.png']);
  assert.match(read('@\\69mport "b.css" layer(x) supports(display:grid) screen and (width>1px);', sheets).css, /^\s*@layer x\{@supports \(display:grid\)\{@media screen and \(width>1px\)\{\s*i\{/);
  // Only at the top, as in a browser.
  for (const css of ['p{color:red}@import "b.css";', '@media screen{@import "b.css";}', '@import "missing.css";']) assert.doesNotMatch(read(css, sheets).css, /i\{|import/, css);
});

test('a list of layers leaves the imports after it as they are', () => {
  const sheets = { 'a.css': 'i{top:0}' };
  for (const list of ['@layer a;', '@layer a, b.c;', '@layer a;/* x */ @layer b;', '@layer a/* x */;', '@LAYER a;']) {
    assert.match(read(`${list}@import "a.css";`, sheets).css, /i\{\s*top:\s*0/, list);
  }
  for (const other of ['@layer a{}', '@layer a{b{top:1px}}', 'b{top:1px}', '@layer a;b{top:1px}', '@media print{}']) {
    assert.doesNotMatch(read(`${other}@import "a.css";`, sheets).css, /i\{/, other);
  }
});

test('a broken style ends where it does in a browser', () => {
  assert.match(read('p{x:"\n;background:url(a)}').css, /x: ! \n;background:url\(/);
  assert.deepEqual(read('p{background:url(x"y);background:url(z)}').asked, ['z']);
  assert.deepEqual(read('i{background:url(/*)}*/;background:url(z)}').asked, ['/*', 'z']);
  assert.equal(read('p{a:(b').css, 'p{a:(b)}');
});

test('a style nested without end is refused, and soon', () => {
  const start = performance.now();
  for (const open of ['calc(', 'image-set(', '(', '[', '{', '@media{', '@x{', 'a{b:c(']) assert.throws(() => read(open.repeat(40000)), /too deep/, open);
  // And many in a row aren't looked through again for each.
  for (const row of ['@media ', '@layer ', '@layer a;', '@import ', '@x ', 'url(', 'image-set(a)', ')', '@import "a.css";']) read(row.repeat(40000));
  assert.ok(performance.now() - start < 3000, `${Math.round(performance.now() - start)} ms`);
  assert.doesNotThrow(() => read(`p{width:${'calc('.repeat(150)}1px${')'.repeat(150)}}`));
});
