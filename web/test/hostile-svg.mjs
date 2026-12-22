// Hostile SVG files, addresses and styles, from a review. The long lines are as
// they were found: each tries many ways at once.

const b64 = (s) => Buffer.from(s).toString('base64');
const X = `xmlns="http://www.w3.org/2000/svg" xmlns:h="http://www.w3.org/1999/xhtml" xmlns:xlink="http://www.w3.org/1999/xlink"`;
/// What an SVG tries to load from `u`.
const leak = (u) => `<h:link rel="stylesheet" href="${u}l"/><style>@import url(${u}i);rect{fill:u\\72l(${u}f#a)}</style><filter id="f"><feFlood/></filter><rect width="9" height="9"/>`;
const doc = (x, pre = '') => `${pre}<svg ${X}>${x}</svg>`;
const d = (s, t = 'image/svg+xml') => `data:${t};base64,${b64(s)}`;
/// A page that uses the address `a` in every place for a picture or a part of one.
const uses = (a, frag = '#f') => `<p style="filter:url(${a}${frag});mask:url(${a}${frag})">x</p><svg width="50" height="50"><rect width="9" height="9" fill="url(${a}${frag})" filter="url(${a}${frag})"/><image href="${a}${frag}" width="9" height="9"/></svg><img src="${a}${frag}">`;
/// A font that has one table.
const ttf = (tag) => {
  const t = Buffer.alloc(28 + 40);
  t.writeUInt32BE(0x00010000, 0);
  t.writeUInt16BE(1, 4);
  t.write(tag, 12);
  t.writeUInt32BE(28, 20);
  t.writeUInt32BE(40, 24);
  return t;
};

/// Files of the site, by path.
export const FILES = (at) => {
  const u = at('svg-file');
  return {
    'assets/a.svg':doc(leak(u)),
    'assets/dtd.svg':doc('&e;<rect width="9" height="9"/>',`<!DOCTYPE svg [<!ENTITY e SYSTEM "${u}e"><!ENTITY % p SYSTEM "${u}p">%p;<!ENTITY q '<h:link xmlns:h="http://www.w3.org/1999/xhtml" rel="stylesheet" href="${u}q"/>'>]>`),
    'assets/ent.svg':doc('&q;<rect width="9" height="9"/>',`<!DOCTYPE svg [<!ENTITY q '<h:link xmlns:h="http://www.w3.org/1999/xhtml" rel="stylesheet" href="${u}q"/>'>]>`),
    'assets/att.svg':`<!DOCTYPE svg [<!ATTLIST svg style CDATA "filter:url(${u}at#f)" xml:base CDATA "${u}base"><!ENTITY l "${u}ent">]><svg ${X}><style>rect{filter:url(&l;#f)}</style><rect width="9" height="9" fill="url(&l;#a)"/></svg>`,
    'assets/pi.svg':doc('<filter id="f"/>',`<?xml version="1.0"?><?xml-stylesheet type="text/css" href="${u}pi"?><?xml-stylesheet type="text/xsl" href="${u}xsl"?>`),
    'assets/nest.svg':doc(`<image href="${d(doc(leak(u+'n')))}#f" width="9" height="9"/><image href="a.svg#f" width="9" height="9"/><image href="nest.svg" width="9" height="9"/><svg>${leak(u+'m')}</svg><style>rect{filter:url(a.svg#f)}</style><rect style="filter:url('${d(doc(leak(u+'o')))}#f')" width="9" height="9"/>`),
    'assets/cdata.svg':doc(`<style><![CDATA[]]>]]&gt;<![CDATA[@import "${u}cd";</style><h:link rel="stylesheet" href="${u}cl"/>]]></style><title>&lt;/title>&lt;h:link rel="stylesheet" href="${u}ct"/></title><rect id="&quot;/>&lt;h:link rel='stylesheet' href='${u}q2'/>" width="9" height="9"/>`),
    'assets/ns.svg':`<x:svg xmlns:x="http://www.w3.org/2000/svg" xmlns="http://www.w3.org/1999/xhtml"><link rel="stylesheet" href="${u}ns"/><x:style>@import "${u}nt";</x:style><x:g xmlns:x="http://www.w3.org/1999/xhtml"><x:link rel="stylesheet" href="${u}nu"/></x:g><x:filter id="f"/></x:svg>`,
    'assets/u16.svg':Buffer.concat([Buffer.from([0xff,0xfe]),Buffer.from(doc(leak(u+'u')),'utf16le')]),
    'assets/enc.svg':`<?xml version="1.0" encoding="UTF-7"?>${doc(leak(u+'w'))}`,
    'assets/two.png':Buffer.concat([Buffer.from('\x89PNG\r\n\x1a\n','latin1'),Buffer.from(doc(leak(u+'t')))]),
    'assets/two.gif':`GIF89a<!--${doc(leak(u+'g'))}`,'assets/two.svg':`GIF8${doc(leak(u+'gs'))}`,'assets/bm.svg':`BM${doc(leak(u+'bm'))}`,
    'assets/f1.ttf':ttf('SVG '),
    'assets/f2.ttf':ttf('head'),
    'assets/x.css':`p{filter:url(a.svg#f);background:url(nest.svg#f)}@import "${u}late";`,'assets/y.css':`@import url(${u}y) layer(a) supports(display:grid) screen;@import "x.css" layer(a;b{filter:url(${u}z#f)}) supports(background:url(${u}s)) screen{};p{color:red}`,
  };
};

const A = '{{ assets_url }}';
const NAMES = ['a', 'dtd', 'ent', 'att', 'pi', 'nest', 'cdata', 'ns', 'u16', 'enc', 'two', 'bm'];

/// Pages, as in hostile-pages.mjs.
export const PAGES = {
  ...Object.fromEntries(NAMES.map((name) => [`file ${name}.svg`, () => uses(`${A}/${name}.svg`)])),
  'no # part': () => uses(`${A}/a.svg`,'')+uses(`${A}/pi.svg`,''),
  'two kinds': () => uses(`${A}/two.png`)+uses(`${A}/two.gif`)+uses(d(`GIF8`+doc(''),'image/svg+xml')),
  'data types': (at) => [ 'image/svg+xml;charset=utf-7','IMAGE/SVG+XML','text/xml','application/xhtml+xml','text/html','image/png','application/xml',''].map((t,i)=>uses(`data:${t};base64,${b64(doc(leak(at('t'+i))))}`)).join(''),
  'data spelt oddly': (at) => [`data:image/svg+xml,${encodeURIComponent(doc(leak(at('o1'))))}`,`dAtA:image/svg+xml;x=","  ;base64,${b64(doc(leak(at('o2'))))}`,`data:image/svg+xml;base64 ,${b64(doc(leak(at('o3')))).replace(/(.{9})/g,'$1 ')}`,` data:image/svg+xml,%2523f%23f${encodeURIComponent(doc(leak(at('o4'))))}`].map(x=>`<img src='${x}#f'><p style='filter:url("${x}#f")'>x</p><p style="filter:url(&#34;${x.replace(/"/g,'\\22 ')}%23f&#34;)">x</p>`).join(''),
  'fonts': () => `<style>@font-face{font-family:a;src:url(${A}/f1.ttf)}@font-face{font-family:b;src:url(${A}/f2.ttf),url(${A}/a.svg#f) format("svg")}p{font-family:a,b}</style><p>text</p>`,
  'site css': () => `<link rel="stylesheet" href="${A}/x.css"><link rel="stylesheet" href="${A}/y.css" media="screen{}p{filter:url(${A}/a.svg#f)}"><p>x</p><b>b</b>`,
  'svg attributes': (at) => ['fill','stroke','filter','mask','clip-path','cursor','marker-start','marker-mid','marker-end','color','font-family','transform','stop-color','flood-color','in','values'].map((n,i)=>`<svg width="20" height="20"><path d="M0 0L9 9L3 3" ${n}="${[`url(${d(doc(leak(at('v'+i))))}#f)`,`u&#92;72l('${d(doc(leak(at('v'+i))))}#f')`,`\\url( ${at('v'+i)}#f )`,`var(--q,url(${at('v'+i)}#f))`][i%4]}"/></svg>`).join(''),
  'style attribute ends its rule': (at) => [`}p{filter:url(${d(doc(leak(at('b1'))))}#f)`,`;}@import '${at('b2')}';{`,`--x:{;filter:url(${d(doc(leak(at('b3'))))}#f)}`,`color:red;filter:/**/url(/**/'${d(doc(leak(at('b4'))))}#f')`,`filter:url('${d(doc(leak(at('b5'))))}#f'`,`filter:url(&#0;${d(doc(leak(at('b6'))))}#f)`,`filter:url('\\&#10;${d(doc(leak(at('b7'))))}#f')`].map(v=>`<p style="${v}">x</p>`).join(''),
  'words that join': (at) => {const s=`'${d(doc(leak(at('j'))))}#f'`;return ['u@x;rl(','u<!-- -->rl(','u/**/rl(','ur@foo{}l(','url@bar;(','u\\\nrl(','\\75\\72\\6c(','@import;url(','u\\0rl(','url\\(','-url(','url(/**/','url(\\\n','1url(','#url(','@url(','url (','URL(',"url('a' ",'url(var(--w))','var(--w)','src(','url(\ufeff','url(\u000b'].map((x,i)=>`<style>p.j${i}{--w:${s};filter:${x}${s})}</style><p class="j${i}">x</p>`).join('')},
  'parts in custom properties': (at) => {const a=d(doc(leak(at('c'))))+'#f';return `<style>:root{--a:url(;--b:"${a}";--c:);--d:url("${a}");--e:${a};--f:src}p{filter:var(--a)var(--b)var(--c)}b{filter:var(--d)}i{filter:url(var(--b))}u{filter:src(var(--b))}s{filter:env(x,url("${a}"))}em{filter:var(--z,url('${a}'))}q{filter:if(else:url("${a}"))}@function --g(){result:url("${a}")}q{mask:--g()}@property --h{syntax:"<url>";inherits:true;initial-value:url("${a}")}p{mask:var(--h)}@property --h2{syntax:"*";inherits:true;initial-value:"${a}"}b{mask:url(var(--h2))}</style><p>x</p><b>x</b><i>x</i><u>x</u><s>x</s><em>x</em><q>x</q>`},
  'groups of rules': (at) => {const a=d(doc(leak(at('g'))))+'#f';return ['@layer a,b;@layer a{','@media all{','@supports (filter:url("X")){','@supports not (x:y){','@container style(--x:url("X")){','@scope (:root){','@starting-style{','@layer{@media all{@layer{','p{&{','@supports font-tech(color-svg){','@position-try --x{','@counter-style c{symbols:url("X")','@font-feature-values f{','@page{@top-left{content:url("X")}}@media all{','@document url("X"){','@-moz-document url-prefix(){','@keyframes k{from{filter:url("X")}}p{animation:k 1s infinite}@media all{'].map(g=>`<style>${g.replaceAll('X',a)}p{filter:url("${a}")}}}}</style>`).join('')+'<p>x</p>'},
  'surrogates and NUL': (at) => `<style>p{x:"\ud800";y:\0;filter:url("${d(doc(leak(at('n'))))}#f")}\0p{filter:u\0rl("${d(doc(leak(at('n2'))))}#f")}</style><p>x</p>`,
  'styles in svg in html': (at) => `<svg><style type="text/css" media="all">p{filter:url("${d(doc(leak(at('h'))))}#f")}</style><style><![CDATA[p{mask:url("${d(doc(leak(at('h2'))))}#f")}]]></style><style>p{clip-path:url(&#34;${d(doc(leak(at('h3'))))}#f&#34;)}<g/>p{clip-path:url("${d(doc(leak(at('h4'))))}#f")}</style></svg><p>x</p>`,
  'picture sets': (at) => `<img srcset="${d(doc(leak(at('p'))))}#f 1x, ${at('p2')} 2x"><picture><source type="image/svg+xml" srcset="${A}/a.svg#f"><img src="${A}/nest.svg#f"></picture><input type="image" src="${A}/a.svg#f"><table background="${A}/a.svg#f"><tr><td background="${A}/pi.svg#f">x</table><body background="${A}/a.svg#f">`,
  'a list of films': (at) => {
    const list = (name) => `data:application/vnd.apple.mpegurl;base64,${b64(`#EXTM3U\n#EXTINF:1,\n${at(name)}\n`)}`;
    return `<video autoplay poster="${at('p')}" src="${list('a')}"><source src="${list('b')}"><track default src="${at('t')}"></video><audio autoplay src="${list('c')}"></audio><p>after</p>`;
  },
};
