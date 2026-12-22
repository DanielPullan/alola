// What the preview may show of a page. All that isn't named here is left out.

const words = (text) => new Set(text.trim().split(/\s+/));

export const HTML = words(`
  html head body address article aside footer header h1 h2 h3 h4 h5 h6 hgroup main nav section search
  blockquote dd div dl dt figcaption figure hr li menu ol p pre ul center dir
  a abbr acronym b bdi bdo big br cite code data del dfn em font i ins kbd mark nobr q rp rt ruby s samp small span
  strike strong sub sup time tt u var wbr noscript
  area audio img map picture source track video
  caption col colgroup table tbody td tfoot th thead tr
  button datalist fieldset form input label legend meter optgroup option output progress select textarea
  details dialog summary`);

/// Shapes, words and paint. Nothing that moves or changes other elements, and
/// no HTML inside.
export const SVG = words(`
  svg g defs symbol use switch path rect circle ellipse line polyline polygon text tspan textPath image a
  clipPath mask pattern marker linearGradient radialGradient stop filter feBlend feColorMatrix feComponentTransfer
  feComposite feConvolveMatrix feDiffuseLighting feDisplacementMap feDistantLight feDropShadow feFlood feFuncA feFuncB
  feFuncG feFuncR feGaussianBlur feMerge feMergeNode feMorphology feOffset fePointLight feSpecularLighting feSpotLight
  feTile feTurbulence`);

/// Left out with all that is in them. Of other unknown elements, such as those
/// that a script would bring to life, what is in them stays.
export const GONE = words(`
  script style template link meta base title iframe object embed applet frame frameset portal fencedframe noembed noframes
  param animate animateMotion animateTransform animateColor set discard mpath foreignObject`);

/// None of these holds an address. Those that do are handled one by one.
export const HTML_ATTRIBUTES = words(`
  id class title lang dir hidden tabindex role inert popover popovertarget popovertargetaction
  abbr align alt bgcolor border cellpadding cellspacing char charoff checked clear color cols colspan compact controls
  coords datetime default disabled face for frame headers height high hspace label link alink vlink text loop low max
  maxlength media min minlength multiple muted name noshade nowrap open optimum pattern placeholder playsinline preload
  readonly required reversed rows rowspan rules scope selected shape size sizes span srclang start step summary type
  usemap valign value vspace width wrap`);

export const SVG_ATTRIBUTES = words(`
  id class lang role tabindex viewBox preserveAspectRatio version width height x y x1 y1 x2 y2 dx dy cx cy r rx ry fx fy
  fr d points pathLength transform rotate textLength lengthAdjust startOffset method spacing side offset
  gradientUnits gradientTransform spreadMethod patternUnits patternContentUnits patternTransform clipPathUnits maskUnits
  maskContentUnits markerUnits markerWidth markerHeight refX refY orient filterUnits primitiveUnits in in2 result mode
  type values tableValues slope intercept amplitude exponent operator k1 k2 k3 k4 order kernelMatrix divisor bias targetX
  targetY edgeMode preserveAlpha surfaceScale diffuseConstant specularConstant specularExponent limitingConeAngle azimuth
  elevation pointsAtX pointsAtY pointsAtZ z scale xChannelSelector yChannelSelector stdDeviation radius baseFrequency
  numOctaves seed stitchTiles
  alignment-baseline baseline-shift clip-path clip-rule color color-interpolation color-interpolation-filters cursor
  direction display dominant-baseline fill fill-opacity fill-rule filter flood-color flood-opacity font-family font-size
  font-size-adjust font-stretch font-style font-variant font-weight image-rendering letter-spacing lighting-color
  marker-end marker-mid marker-start mask mask-type opacity overflow paint-order pointer-events shape-rendering stop-color
  stop-opacity stroke stroke-dasharray stroke-dashoffset stroke-linecap stroke-linejoin stroke-miterlimit stroke-opacity
  stroke-width text-anchor text-decoration text-rendering transform-origin unicode-bidi vector-effect visibility
  word-spacing writing-mode`);
