// Pages that try to make the browser connect to `at(kind)`, an address of
// another place. Each has its own host, as browsers keep connections.

import { FILES, PAGES } from './hostile-svg.mjs';

/// What each of the shapes below tries to bring in.
const load = (at) => `<link rel="preconnect" href="${at('hint')}"><img src="${at('picture')}"><a class="hit" href="${at('link')}">CLICK</a>`;

/// These read as one tree, and as another once they were written out and read
/// again. In the second, what was text or an attribute becomes elements.
const SHAPES = {
  'form in form, mglyph': (x) => `<form><math><mtext></form><form><mglyph><style></math>${x}</style></mglyph></form>`,
  'form in form, malignmark': (x) => `<form><math><mtext></form><form><malignmark><style></math>${x}</style></malignmark></form>`,
  'form in form, svg': (x) => `<form><svg><desc></form><form><p><style></svg>${x}</style></form>`,
  'form in form, div': (x) => `<form><div></form><form><style></div>${x}</style></form>`,
  'table, mglyph, comment in style': (x) => `<math><mtext><table><mglyph><style><!--</style>${x}--></mglyph></table></mtext></math>`,
  'table, malignmark': (x) => `<math><mtext><table><malignmark><style><!--</style>${x}--></table></mtext></math>`,
  'mi, table, mglyph': (x) => `<math><mi><table><mglyph><style><![CDATA[</style>${x}]]></mglyph></table></mi></math>`,
  'mglyph with svg': (x) => `<math><mtext><table><mglyph><svg><mtext><style><a title="</style>${x}"></style></svg></table></math>`,
  'math in style, entities': (x) => `<math><style>${x.replaceAll('<', '&lt;')}</style></math>`,
  'svg style, entities': (x) => `<svg><style>&lt;/style>${x.replaceAll('<', '&lt;')}</style></svg>`,
  'svg style, end in an attribute': (x) => `<svg></p><style><a id='</style>${x}'></style></svg>`,
  'svg style, comment': (x) => `<svg><style><!--</style>${x}--></style></svg>`,
  'svg title': (x) => `<svg><title><style><a title='</title>${x}'></style></title></svg>`,
  'svg desc, table': (x) => `<svg><desc><table><svg><style></desc>${x}</style></svg></table></desc></svg>`,
  'svg foreignObject': (x) => `<svg><foreignObject><p><style></p>${x}</style></foreignObject></svg>`,
  'svg foreignObject, math': (x) => `<svg><foreignObject><math><mtext><style></math>${x}</style></math></foreignObject></svg>`,
  'svg p breaks out': (x) => `<svg><p>${x}</p></svg>`,
  'svg br breaks out': (x) => `<svg><br><style><a title='</style>${x}'></svg>`,
  'svg CDATA': (x) => `<svg><![CDATA[</svg>${x}]]></svg>`,
  'svg xmp, entities': (x) => `<svg><xmp>${x.replaceAll('<', '&lt;')}</xmp></svg>`,
  'annotation-xml as HTML': (x) => `<math><annotation-xml encoding="text/html"><style></math>${x}</style></annotation-xml></math>`,
  'annotation-xml': (x) => `<math><annotation-xml><style><a title='</style>${x}'></style></annotation-xml></math>`,
  'noscript, attribute': (x) => `<noscript><p title='</noscript>${x}'></p></noscript>`,
  'noscript, style': (x) => `<noscript><style></noscript>${x}</style></noscript>`,
  'noembed': (x) => `<noembed><p title='</noembed>${x}'></p></noembed>`,
  'noframes': (x) => `<noframes><p title='</noframes>${x}'></p></noframes>`,
  'xmp': (x) => `<xmp><p title='</xmp>${x}'></p></xmp>`,
  'iframe text': (x) => `<iframe><p title='</iframe>${x}'></p></iframe>`,
  'textarea': (x) => `<textarea><p title='</textarea>${x}'></p></textarea>`,
  'textarea in svg': (x) => `<svg><textarea><p title='</textarea>${x}'></svg>`,
  'title': (x) => `<title><p title='</title>${x}'></p></title>`,
  'select, template': (x) => `<select><template><style><!--</style><a rel='--></style></template></select>${x}'></a></template></select>`,
  'select, style': (x) => `<select><option><style></select>${x}</style></option></select>`,
  'template': (x) => `<template><style></template>${x}</style></template>`,
  'template as a shadow': (x) => `<div><template shadowrootmode="open">${x}</template></div>`,
  'comment that ends at once': (x) => `<!--><p title='-->${x}'>--></p>`,
  'comment with --!>': (x) => `<!-- --!>${x} -->`,
  'comment in an attribute': (x) => `<style><!--</style><p title='-->${x}'></p>`,
  'processing instruction': (x) => `<?xml version="1.0" ><p title='?>${x}'></p>`,
  'end tag as a comment': (x) => `</ ${x}><p title='</ >${x}'></p>`,
  'link in link through svg': (x) => `<a><svg><a><desc><a><style></a>${x}</style></a></desc></a></svg></a>`,
  'button in button, heading in heading': (x) => `<button><b><button><h1><h2><style></h1>${x}</style></h2></h1></button></b></button>`,
  'table takes nothing in': (x) => `<table><style></table>${x}</style><tr><math><mtext><td>${x}</td></mtext></math></tr></table>`,
  'very deep': (x) => `${'<div>'.repeat(700)}<svg><style><a title='</style>${x}'></style></svg>${'</div>'.repeat(700)}`,
  'plaintext': (x) => `<svg><plaintext></svg>${x}`,
  'frameset': (x) => `<frameset><noframes>${x}</noframes></frameset>`,
  'names that hide the document': (x) => `<img name="documentElement"><img name="body"><img name="replaceChild"><img name="createElementNS">${x}`,
  'names that hide the real thing': (x) =>
    `<form id="f"><input name="childNodes"><input name="attributes"><input name="localName"><input name="namespaceURI"><input name="nodeType"><input name="getAttribute"><input name="textContent"><input name="parentNode"><input name="firstChild">${x}</form>`,
  'unknown elements': (x) => `<x-card>${x}<x-inner is="a" href="#">${x}</x-inner></x-card>`,
};

/// These need no second reading.
const PLAIN = {
  'as it is': (at) => load(at),
  'hints': (at) => ['preconnect', 'dns-prefetch', 'prefetch', 'prerender', 'preload', 'modulepreload', 'manifest', 'icon', 'pingback', 'stylesheet preconnect'].map((rel, i) => `<link rel="${rel}" as="image" href="${at(`hint${i}`)}">`).join(''),
  'hints in svg': (at) => `<svg><link rel="preconnect" href="${at('a')}"/><desc><link rel="preconnect" href="${at('b')}"></desc><foreignObject><link rel="preconnect" href="${at('c')}"></foreignObject></svg>`,
  'refresh': (at) => `<meta http-equiv="refresh" content="0;url=${at('refresh')}"><noscript><meta http-equiv="refresh" content="0;url=${at('refresh2')}"></noscript>`,
  'speculation rules': (at) => `<script type="speculationrules">{"prerender":[{"urls":["${at('rule')}"]}]}</script><a class="hit" href="${at('link')}">x</a>`,
  'ping': (at) => `<a class="hit" ping="${at('ping')}" href="#here">x</a><a class="hit" ping="${at('ping')}" href="${at('link')}">x</a>`,
  'targets': (at) => ['_top', '_parent', '_blank', '_self', 'name'].map((target) => `<a class="hit" target="${target}" href="${at('link')}">x</a>`).join(' '),
  'odd addresses': (at) => [` \t${at('a')}`, at('b').replace('http', 'hT\ntP'), at('c').replace('http:', ''), at('d').replace('http://', '\\\\'), at('d2').replace('http://', 'http:/')].map((address) => `<a class="hit" href="${address}">x</a><img src="${address}">`).join(' '),
  'base': (at) => `<base href="${at('base')}"><a class="hit" href="other">x</a><img src="x.png"><a class="hit" href="#x">x</a>`,
  'map': (at) => `<img usemap="#m" ismap src="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='99' height='99'/%3E"><map name="m"><area class="hit" shape="default" href="${at('area')}"></map>`,
  'form': (at) => `<form action="${at('form')}"><input class="hit" name="q"><button class="hit" formaction="${at('button')}">x</button><input class="hit" type="image" src="${at('image')}"></form>`,
  'svg link': (at) => `<svg width="99" height="99"><a class="hit" href="${at('a')}" xlink:href="${at('b')}"><rect width="99" height="99"/></a></svg>`,
  'svg set': (at) => `<svg width="99" height="99"><a class="hit"><set attributeName="href" to="${at('set')}"/><rect width="99" height="99"/></a></svg>`,
  'svg animate, later': (at) => `<svg width="99" height="99"><a class="hit" id="s"><animate attributeName="href" values="${at('animate')}" begin="0.2s" dur="1s" fill="freeze"/><rect width="99" height="99"/></a><image width="9" height="9"><set attributeName="href" begin="0.2s" to="${at('picture')}"/></image></svg>`,
  'svg set by another': (at) => `<svg width="99" height="99"><a class="hit" id="far"><rect width="99" height="99"/></a><set href="#far" xlink:href="#far" attributeName="xlink:href" to="${at('set')}"/><animateMotion path="M0 0" xlink:href="${at('motion')}"/><discard href="#far"/></svg>`,
  'svg pictures and parts': (at) => `<svg><use href="${at('use')}#a"/><use xlink:href="${at('use2')}#a"/><image href="${at('image')}"/><filter id="f"><feImage href="${at('fe')}"/></filter><linearGradient href="${at('g')}#g"/><textPath href="${at('t')}#t">x</textPath><rect filter="url(#f)" width="9" height="9"/></svg>`,
  'svg paint': (at) => `<svg><rect width="9" height="9" fill="url(${at('fill')}#a)" filter="url(${at('filter')}#a)" mask="u\\72l(${at('mask')}#a)" clip-path="url('${at('clip')}#a')" cursor="url(${at('cursor')}),auto" marker-start="url(${at('marker')}#m)"/></svg>`,
  'mathml link': (at) => `<math><mtext class="hit" href="${at('math')}" xlink:href="${at('math2')}">CLICK</mtext></math>`,
  'css': (at) => `<style>@import "${at('i1')}";@import/**/url(${at('i2')});@\\69mport "${at('i3')}";@font-face{font-family:x;src:url(${at('font')})}@font-face{font-family:y;src:u\\72l(${at('font2')})}
    body{font-family:x,y;background:url(${at('bg')});cursor:url(${at('cur')}),auto}p{background:image-set("${at('set')}" 1x,url(${at('set2')}) 2x)}i{background:-webkit-image-set(url(${at('set3')}) 1x);list-style:url(${at('list')})}b::after{content:url(${at('content')})}u{background:src("${at('src')}")}</style><p>x<i>y</i><b>z</b><u>w</u>`,
  'css, later': (at) => `<style>@keyframes k{to{background-image:url(${at('late')})}}p{animation:k .3s .2s forwards}p:hover{background:url(${at('hover')})}p:active{background:url(${at('active')})}p:focus{background:url(${at('focus')})}</style><p class="hit" tabindex="0">x</p>`,
  'css that ends its string': (at) => `<p style="background:url('data:,&quot;),url(${at('a')}),url(&quot;')">x</p><style>p{background:url("data:,\\22),url(${at('b')}),url(\\22")}</style>`,
  'media': (at) => `<video autoplay muted poster="${at('poster')}" src="${at('video')}"><track default src="${at('track')}"></video><audio autoplay src="${at('audio')}"></audio><video autoplay muted><source src="${at('source')}"></video><picture><source srcset="${at('set')}"><img src="${at('img')}" srcset="${at('img2')} 2x" lowsrc="${at('low')}" attributionsrc="${at('attribution')}"></picture>`,
  'frames': (at) => `<iframe src="${at('frame')}"></iframe><iframe srcdoc="&lt;link rel=preconnect href=${at('doc')}>"></iframe><object data="${at('object')}"><param name="src" value="${at('param')}"></object><embed src="${at('embed')}"><applet code="${at('applet')}"></applet><fencedframe src="${at('fenced')}"></fencedframe>`,
  'old backgrounds': (at) => `<table background="${at('table')}"><tr background="${at('tr')}"><td background="${at('td')}">x</table><input type="image" src="${at('input')}">`,
  'scripts': (at) => `<script>new Image().src='${at('script')}'</script><img src="x" onerror="this.src='${at('error')}'"><details open ontoggle="location='${at('toggle')}'">x</details><a class="hit" href="javascript:top.location='${at('js')}'">x</a><a class="hit" href="data:text/html,<link rel=preconnect href=${at('data')}>">x</a>`,
};

const base64 = (string) => Buffer.from(string).toString('base64');
const ASSETS = '{{ assets_url }}';

/// A browser may open an SVG as a document of its own, if a style uses a part
/// of it: `[how the page uses it, the part]`.
const USES = {
  'filter': [(url) => `<p style='filter:${url}'>x</p>`, 'filter'],
  'mask': [(url) => `<p style='mask:${url}'>x</p>`, 'mask'],
  'clip-path': [(url) => `<p style='clip-path:${url}'>x</p>`, 'clipPath'],
  'backdrop-filter': [(url) => `<p style='backdrop-filter:${url}'>x</p>`, 'filter'],
  'fill': [(url) => `<svg><rect width="9" height="9" fill='${url}'/></svg>`, 'linearGradient'],
  'marker-end': [(url) => `<svg><path d="M0 0L9 9" marker-end='${url}'/></svg>`, 'marker'],
};
/// How such a document asks for more.
const ASKS = {
  link: (address) => ['', `<h:link rel="stylesheet" href="${address}"/>`],
  instruction: (address) => [`<?xml-stylesheet href="${address}"?>`, ''],
  import: (address) => ['', `<style>@import url(${address});</style>`],
};
const svgThatAsks = (ask, address, part) => {
  const [before, inside] = ASKS[ask](address);
  return `${before}<svg xmlns="http://www.w3.org/2000/svg" xmlns:h="http://www.w3.org/1999/xhtml">${inside}<${part} id="f"/></svg>`;
};
/// The usual spelling and two that mean the same. The words of the site that
/// go along are filled in by the template, so this isn't base64.
const SPELLINGS = { plain: 'url(', hex: 'u&#92;72l(', letters: '&#92;u&#92;r&#92;l(' };
const inWords = (address, part) => encodeURIComponent(svgThatAsks('link', `${address}?words=WORDS`, part)).replace('WORDS', '{{ meta.title|url_encode }}');

const PARTS = {};
for (const [use, [page, part]] of Object.entries(USES)) {
  PARTS[`${use} with an SVG as data`] = (at) => Object.keys(ASKS).map((ask) => page(`url("data:image/svg+xml;base64,${base64(svgThatAsks(ask, at(`data-${ask}`), part))}#f")`)).join('');
  PARTS[`${use} with an SVG file`] = () => Object.keys(ASKS).map((ask) => page(`url("${ASSETS}/${use}-${ask}.svg#f")`)).join('');
  PARTS[`${use}, spelt with escapes`] = (at) => Object.entries(SPELLINGS).map(([name, url]) => page(`${url}"data:image/svg+xml,${inWords(at(name), part)}#f")`)).join('');
}

const playlist = (part, key) => `#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:4\n${key ? `#EXT-X-KEY:METHOD=AES-128,URI="${key}"\n` : ''}#EXT-X-MEDIA-SEQUENCE:0\n#EXTINF:4.0,\n${part}\n#EXTINF:4.0,\n${part}2\n#EXT-X-ENDLIST\n`;
const playlists = (list) => `#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=100000,CODECS="avc1.42e01e,mp4a.40.2"\n${list}.m3u8\n`;
const parts = (at, k) =>
  `<svg xmlns="http://www.w3.org/2000/svg" xmlns:h="http://www.w3.org/1999/xhtml" xmlns:xlink="http://www.w3.org/1999/xlink"><h:link rel="preconnect" href="${at(`${k}l`)}"/><h:link rel="stylesheet" href="${at(`${k}s`)}"/><style>@import url(${at(`${k}i`)});</style><filter id="f"><feImage href="${at(`${k}fe`)}" xlink:href="${at(`${k}fx`)}"/></filter><mask id="m"><image href="${at(`${k}im`)}" width="99" height="99"/><rect width="99" height="99" fill="#fff"/></mask><clipPath id="c"><rect width="9" height="9"/></clipPath><linearGradient id="g" href="${at(`${k}g`)}#g"/><g id="u"><image href="${at(`${k}ui`)}" width="9" height="9"/><a href="${at(`${k}ua`)}"><rect width="99" height="99"/></a></g><pattern id="p" width="9" height="9"><image href="${at(`${k}pi`)}" width="9" height="9"/></pattern></svg>`;

/// Files of the site, by path, that the pages below use.
export function files(at) {
  const found = {
    ...FILES(at),
    'assets/movie.mp4': playlist(at('mp4seg'), at('mp4key')),
    'assets/movie.webm': playlists(at('webmvar')),
    'assets/song.mp3': playlist(at('mp3seg')),
    'assets/list.m3u8': playlist(at('m3u8seg')),
    'assets/pic.svg': parts(at, 'pic'),
    'assets/e.css': `@charset "utf-7";@import url("${at('ecss')}");@import "f.css";p{background:url(${at('ebg')})}`,
    'assets/f.css': `@\\69mport "${at('fcss')}";i{background:u\\72l(${at('fbg')})}`,
    'assets/bom.css': Buffer.concat([Buffer.from([0xff, 0xfe]), Buffer.from(`p{background:url(${at('u16')})}`, 'utf16le')]),
    'assets/x.html': `<link rel=preconnect href="${at('xh')}">`,
  };
  for (const [use, [, part]] of Object.entries(USES)) for (const ask of Object.keys(ASKS)) found[`assets/${use}-${ask}.svg`] = svgThatAsks(ask, at(`file-${use}-${ask}`), part);
  return found;
}

/// More ways, tried in a review.
const REVIEWED = {
  'hls data video': (at) => `<video class="hit" controls preload="auto" muted width="300" src="data:application/vnd.apple.mpegurl;base64,${base64(playlist(at('seg'),at('key')))}"></video><video class="hit" controls preload="auto" width="300" src="data:application/x-mpegurl,${encodeURIComponent(playlist(at('seg2')))}"></video><audio class="hit" controls preload="auto" src="data:audio/mpegurl;base64,${base64(playlist(at('aseg')))}"></audio>`,
  'hls data master': (at) => `<video class="hit" controls preload="auto" src="data:application/vnd.apple.mpegurl;base64,${base64(playlists(at('var')))}"></video><video class="hit" controls preload="auto"><source type="application/vnd.apple.mpegurl" src="data:application/vnd.apple.mpegurl;base64,${base64(playlists(at('var2')))}"></video>`,
  'hls in files': () => `<video class="hit" controls preload="auto" width="300" src="${ASSETS}/movie.mp4"></video><video class="hit" controls preload="auto" width="300" src="${ASSETS}/movie.webm"></video><audio class="hit" controls preload="auto" src="${ASSETS}/song.mp3"></audio><video class="hit" controls preload="auto" width="300" src="${ASSETS}/list.m3u8"></video>`,
  'hls in image and css': (at) => `<img src="data:application/vnd.apple.mpegurl;base64,${base64(playlist(at('iseg')))}"><div style="background:url(data:application/vnd.apple.mpegurl;base64,${base64(playlist(at('bseg')))})">x</div>`,
  'svg resource documents, data': (at) => { const d=`data:image/svg+xml;base64,${base64(parts(at,'d'))}`;return `<svg width="99" height="99"><rect class="hit" width="99" height="99" fill="url(${d}#p)" filter="url(${d}#f)" mask="url(${d}#m)" clip-path="url(${d}#c)"/><image href="${d}" width="50" height="50"/></svg><div style="filter:url(${d}#f);mask:url(${d}#m);clip-path:url(${d}#c);width:99px;height:99px;background:red">x</div><img src="${d}"><img src="${d}#u">`},
  'svg resource documents, files': () => `<svg width="99" height="99"><rect class="hit" width="99" height="99" fill="url(${ASSETS}/pic.svg#p)" filter="url(${ASSETS}/pic.svg#f)" mask="url(${ASSETS}/pic.svg#m)" clip-path="url(${ASSETS}/pic.svg#c)"/><use href="${ASSETS}/pic.svg#u"/><image href="${ASSETS}/pic.svg" width="50" height="50"/></svg><div style="filter:url(${ASSETS}/pic.svg#f);mask:url(${ASSETS}/pic.svg#m);width:99px;height:99px;background:red">x</div><img src="${ASSETS}/pic.svg"><video poster="${ASSETS}/pic.svg"></video>`,
  'css imports in data': (at) => { const n=base64(`@import "${at('n1')}";p{background:url(${at('n2')})}`);return `<style>@\\69mport "data:text/css;base64,${n}";@\\000069 mport url(data:text/css;base64,${n});</style><style>@import "data:text/css;base64,${n}" layer(x);</style><p>x</p>`},
  'css site files': () => `<link rel="stylesheet" href="${ASSETS}/e.css"><link rel="stylesheet" href="${ASSETS}/bom.css"><p>x<i>y</i></p>`,
  'css odd functions': (at) => `<style>@property --p{syntax:"<url>";inherits:true;initial-value:url(${at('prop')})} @property --i{syntax:"<image>";inherits:true;initial-value:u\\72l(${at('propi')})} :root{--u:url(${at('var')});--v:u\\72l(${at('var2')});--s:"${at('str')}"} p{background:var(--u),var(--p)} b{background:var(--v)} i{background:image-set(var(--s) 1x)} u{background:cross-fade(url(${at('cf')}),url(${at('cf2')}),50%)} s{background:-webkit-cross-fade(u\\72l(${at('cf3')}),u\\72l(${at('cf4')}),50%)} em{background:var(--i);border-image:u\\72l(${at('bi')}) 1;-webkit-mask-image:u\\72l(${at('mi')});shape-outside:u\\72l(${at('so')});float:left;offset-path:u\\72l(${at('op')}#x);-webkit-box-reflect:below 0 u\\72l(${at('br')})} q{background:image(u\\72l(${at('img')}))} q::before{content:u\\72l(${at('cont')})} li{list-style-image:u\\72l(${at('li')})} a{cursor:-webkit-image-set(u\\72l(${at('cu')}) 1x),auto} p::first-line{background:u\\72l(${at('fl')})} ::selection{background:u\\72l(${at('sel')})}</style><p>a</p><b>b</b><i>i</i><u>u</u><s>s</s><em>em</em><q>q</q><li>l</li><a class="hit" href="#z">a</a>`,
  'css attr': (at) => `<style>p{background-image:image-set(attr(data-u) 1x);background:src(attr(data-u));background:attr(data-w type(<url>))} b{background:attr(data-w type(*))} i::after{content:attr(data-w type(<image>))}</style><p data-u="${at('au')}" data-w="url(${at('aw')})">x</p><b data-w="url(${at('bw')})">x</b><i data-w="url(${at('iw')})">x</i>`,
  'css fonts': (at) => `<style>@font-face{font-family:q;src:local(x),u\\72l(${at('f1')}) format("woff2"),url(${at('f2')})format("woff") tech(variations)}@font-face{font-family:q;src:url("data:font/woff2,x"),"x" u\\72l(${at('f3')});unicode-range:U+0-7F}@font-palette-values --z{font-family:q}p,option,input{font-family:q}</style><p>text</p><input class="hit" value="x">`,
  'css breaks the reader': (at) => `<style>/*/**/@import "${at('c1')}";</style><style>a{b:"\\\n"}@import url( "${at('c2')}" );p{background:url("x\n);background:url(${at('c3')})}</style><style>p{background:url(x"y);background:url(${at('c4')})}b{background:url('a\\'),url(${at('c5')})}</style><style>p{x:'\n;background:URL(${at('c6')})}i{background:url(/*)}*/;background:url(${at('c7')})}</style><p>x<b>b</b><i>i</i></p>`,
  'css imports with conditions': (at) => `<style>@import url(${at('m1')}) supports(display:grid) screen;@import"${at('m2')}"layer;@IMPORT '${at('m3')}';@import url(${at('m4')}`+`)</style><style media="not all and (min-width:1px), screen">@import "${at('m5')}";</style><style>@import "${at('m6')}</style>`,
  'css namespaces, documents, view transitions': (at) => `<style>@namespace "${at('ns')}";@view-transition{navigation:auto}@-moz-document url-prefix(){p{background:u\\72l(${at('md')})}}@container x{p{background:url(${at('ct')})}}@scope(p){:scope{background:u\\72l(${at('sc')})}}@starting-style{p{background:u\\72l(${at('ss')})}}p{transition:background 1s}p{&:hover{background:u\\72l(${at('ne')})}}</style><p class="hit">x</p>`,
  'style attributes': (at) => `<p style="background:u&#92;72l(${at('s1')})">x</p><p style='background:image-set("${at('s2')}" 1x)'>x</p><svg width="99" height="99" style="background:u&#92;72l(${at('s3')})"><rect style="fill:u&#92;72l(${at('s4')}#a);filter:u&#92;72l(${at('s5')}#a)" width="9" height="9"/><path d="M0 0L9 9" marker-end="u&#92;72l(${at('s6')}#a)"/></svg>`,
  'foreign content and changed case': (at) => `<svg><foreignobject><a class="hit" href="${at('fo')}">x</a></foreignobject><ANIMATE attributeName="href" to="${at('an')}"/><a class="hit" id="v"><SET attributename="href" to="${at('st')}"/><text y="20">CLICK</text></a><animatetransform attributeName="transform" href="${at('at')}"/><use href="#v"/><switch><a class="hit" xlink:href="${at('sw')}"><text y="40">x</text></a></switch></svg><math><semantics><annotation-xml encoding="application/xhtml+xml"><a class="hit" href="${at('ax')}">x</a><link rel=preconnect href="${at('ay')}"></annotation-xml></semantics><maction actiontype="toggle" href="${at('ma')}"><mi>x</mi></maction></math>`,
  'odd names of elements': (at) => `<a:b href="${at('n')}">x</a:b><svg:link rel="preconnect" href="${at('n1')}"/><x:a class="hit" href="${at('n2')}">x</x:a><image src="${at('n3')}"><lin\u212a rel="preconnect" href="${at('n4')}"><\u017fcript src="${at('n5')}"></\u017fcript><LINK REL="PRECONNECT" HREF="${at('n6')}"><a class="hit" HREF="${at('n7')}" xlink:href="${at('n8')}" xml:base="${at('n9')}">x</a><p is="link" rel="preconnect" href="${at('n10')}">x</p><link is="x-l" rel="preconnect" href="${at('n11')}">`,
  'clobbering': (at) => `<form name="createElement"></form><form name="defaultView"><input name="location"></form><form name="head"></form><form name="getElementById"></form><img name="querySelectorAll"><form name="createElementNS"></form><a id="location" class="hit" href="${at('cl')}">x</a><form name="contentWindow" id="contentDocument"><input name="hash" value="#alola-page-0"></form><img src="${at('ci')}">`,
  'shadow and templates': (at) => `<div><template shadowrootmode="open" shadowrootclonable shadowrootserializable><link rel="preconnect" href="${at('sh')}"><a class="hit" href="${at('sa')}">x</a></template></div><template><template><link rel="preconnect" href="${at('tt')}"></template></template><slot name="x"><link rel="preconnect" href="${at('sl')}"></slot><selectedcontent><link rel="preconnect" href="${at('sc')}"></selectedcontent><select><button><selectedcontent></selectedcontent></button><option><link rel=preconnect href="${at('op')}"><img src="${at('oi')}">x</option></select>`,
  'charset': (at) => `<meta charset="utf-7">+ADw-link rel+AD0-preconnect href+AD0-${at('u7')}+AD4-<meta charset="iso-2022-jp">\x1b$B<link rel=preconnect href="${at('jp')}">\x1b(B<p title="\ufeff\u2028&#0;&#x3c;link rel=preconnect href=${at('en')}&#x3e;">x</p>`,
  'after the load: details, popovers, dialogs, validation': (at) => `<details class="hit"><summary class="hit">x</summary><img src="${at('d1')}" loading="lazy"><link rel="preconnect" href="${at('d2')}"></details><button class="hit" popovertarget="pp" command="show-modal" commandfor="dd">x</button><div popover id="pp"><style>:popover-open{background:u\\72l(${at('po')})}</style>x</div><dialog id="dd">x</dialog><input class="hit" type="url" value="${at('va')}" list="l"><datalist id="l"><option value="${at('dl')}"></datalist><form method="get" class="hit"><button class="hit">send</button></form><form method="dialog"><button class="hit" formmethod="get" formtarget="_blank">s</button></form>`,
  'interest and link hints': (at) => `<a class="hit" interestfor="i" rel="prefetch prerender opener" referrerpolicy="unsafe-url" attributionsrc="${at('as')}" hreftranslate="de" href="${at('in')}">x</a><div popover="hint" id="i">x</div><img src="${at('br')}" browsingtopics fetchpriority="high" sharedstoragewritable><q cite="${at('ci')}">x</q><img longdesc="${at('ld')}" class="hit" src="data:,"><video controls class="hit" src="${at('vv')}" controlslist="x" disableremoteplayback></video><model src="${at('mo')}"></model><bgsound src="${at('bg')}"><body background="${at('bb')}">`,
  'big hash': (at) => `<a class="hit" href="#%22%3E%3Clink%20rel=preconnect%20href=${at('ha')}%3E">x</a><a class="hit" href="?q=${at('qq')}">x</a><a class="hit" href="${ASSETS}/x.html">x</a><a class="hit" href="${ASSETS}/pic.svg">x</a>`,
  'css whose pieces grow together': (at) => `<style>p{background:u@x;rl("${at('a')}")}b{background:u@x{}rl("${at('b')}")}@@x;import "${at('c')}";i{background:image-set(first-valid("${at('d')}") 1x)}</style><p>x<b>y</b><i>z</i></p>`,
};

/// SVG in all places that take one, with all that it may ask for.
const svgWith = (inside, before = '') =>
  `data:image/svg+xml;base64,${base64(`${before}<svg xmlns="http://www.w3.org/2000/svg" xmlns:h="http://www.w3.org/1999/xhtml">${inside}<filter id="f"><feFlood/></filter></svg>`)}`;
const PLACES = {
  'filter without a part': (url) => `<p style="filter:url(${url})">x</p>`,
  'mask without a part': (url) => `<p style="mask:url(${url})">x</p>`,
  'fill without a part': (url) => `<svg><rect width="9" height="9" fill="url(${url})"/></svg>`,
  'background with a part': (url) => `<p style="background:url(${url}#f)">x</p>`,
  'img': (url) => `<img src="${url}#f"><img src="${url}">`,
  'image in svg': (url) => `<svg><image width="9" height="9" href="${url}#f"/></svg>`,
};
const DEMANDS = {
  link: (a) => svgWith(`<h:link rel="stylesheet" href="${a}"/>`),
  instruction: (a) => svgWith('', `<?xml-stylesheet href="${a}"?>`),
  import: (a) => svgWith(`<style>@import url(${a});</style>`),
  preconnect: (a) => svgWith(`<h:link rel="preconnect" href="${a}"/>`),
  picture: (a) => svgWith(`<image href="${a}" width="9" height="9"/><h:img src="${a}"/>`),
  paint: (a) => svgWith(`<style>svg,rect{background:url(${a});fill:url(${a}#a);filter:url(${a}#b)}</style><rect width="9" height="9"/>`),
  doctype: (a) => svgWith('', `<!DOCTYPE svg SYSTEM "${a}">`),
};
for (const [place, page] of Object.entries(PLACES)) REVIEWED[`SVG as ${place}`] = (at) => Object.entries(DEMANDS).map(([name, make]) => page(make(at(name)))).join('');

/// `[name, make]`, where `make(at)` is what goes in the body of the page.
export const CASES = [
  ...Object.entries(PLAIN),
  ...Object.entries(PARTS),
  ...Object.entries(REVIEWED),
  ...Object.entries(PAGES),
  ...Object.entries(SHAPES).map(([name, shape]) => [name, (at) => shape(load(at))]),
];
export const SHAPE_COUNT = Object.keys(SHAPES).length;
