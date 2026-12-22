// Pages that try to make the browser connect to `at(kind)`, an address of
// another place. Each has its own host, as browsers keep connections.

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

/// `[name, make]`, where `make(at)` is what goes in the body of the page.
export const CASES = [
  ...Object.entries(PLAIN),
  ...Object.entries(SHAPES).map(([name, shape]) => [name, (at) => shape(load(at))]),
];
export const SHAPE_COUNT = Object.keys(SHAPES).length;
