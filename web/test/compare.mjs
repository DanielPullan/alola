// Checks that the program for the browser makes the same files as the one for
// this computer, byte for byte, and the same report:
//
//     node web/test/compare.mjs [FILE.wasm] [NATIVE-PROGRAM] [more SITE folders]
//
// It uses the sample site in corpus/sites/demo, one with pages that ask for too
// much, and one with odd names. Templates that use the time or random numbers
// differ by nature, so give it no site with such ones.
import { execFileSync, spawnSync } from 'node:child_process'
import { cpSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const top = join(here, '../..')
const [wasm = join(top, 'web/dist/alola.wasm'), native = join(top, 'target/release/alola'), ...sites] =
  process.argv.slice(2)
const work = mkdtempSync(join(tmpdir(), 'alola-web-'))
let failed = false

function write(site, files) {
  for (const [name, text] of Object.entries(files)) {
    const path = join(site, name)
    mkdirSync(dirname(path), { recursive: true })
    writeFileSync(path, text)
  }
}

function demo() {
  const site = join(work, 'demo')
  cpSync(join(top, 'corpus/sites/demo'), site, { recursive: true })
  write(site, {
    'config/theme.yml': 'theme: demo\nbase_url: https://island.example/notes\nRssMaker.enabled: true\n',
    // They make robots.txt, a sitemap and a feed, if there is an address.
    'plugins/PicoRobots.php': '<?php',
    'plugins/RssMaker.php': '<?php',
    'images/a.svg': '<svg xmlns="http://www.w3.org/2000/svg"/>',
    'favicon.ico': 'icon',
    'backup.zip': 'no',
  })
  return site
}

/** All that Alola does for plugins, but for the files that the demo has. */
function plugins() {
  const site = join(work, 'plugins')
  const files = {
    'config/config.yml':
      'alola_plugins: [Pagination, PicoTags, PicoSearch, PicoExcerpt, PicoFilePrefixes, TableOfContents, PicoPagesImages, PicoPagesList, pico_categories_page, at_navigation, Redirects, ScheduledPosts, SmallerPictures, RelatedPosts, ReadingTime]\n' +
      'pagination_limit: 2\nRedirects: {old: search}\nSmallerPictures: {width: 40}\nimages_path: assets\n',
    'plugins/PicoAuth.php': '<?php',
    'themes/default/pico-theme.yml': 'api_version: 3\n',
    'themes/default/index.twig':
      '{% for page in paged_pages %}<a href="{{ page.url }}">{{ page.title }}</a>{{ page.excerpt|raw }}{% endfor %}' +
      '{{ pagination_links|raw }}{{ get_all_tags()|join }}{{ (pages|apply_search)|length }}' +
      '{{ content }}{{ current_page.reading_time }}{% for page in related_pages %}{{ page.title }}{% endfor %}' +
      '<link href="{{ plugins_url }}/TableOfContents/style.css">{{ toc }}{{ nested_pages|navigation }}{{ at_navigation.navigation }}' +
      '{% for image in images %}{{ image.name }} {{ image.size }}{% endfor %}{{ pico_categories_page.Notes|join }}',
    'content/index.md': 'Front ![photo](%assets_url%/photo.png)',
    'content/later.md': '---\nDate: 2999-01-01\n---\nx',
    'content/search.md': 'Search',
    'content/long.md': '---\nCategory: Notes\n---\n[toc]\n\n# One\n\n## Two',
  }
  for (let n = 1; n < 6; n++) {
    files[`content/blog/${n}.post${n}.md`] = `---\nTitle: P${n}\nDate: 2016-07-0${n}\nTags: a, b${n}\n---\nText ${n}`
  }
  write(site, files)
  mkdirSync(join(site, 'assets'))
  cpSync(join(top, 'charts/pictures/dorset-1290x2796.png'), join(site, 'assets/photo.png'))
  return site
}

/** Each page has a template or a text that is nested as deep as it can be. */
function deep() {
  const site = join(work, 'deep')
  const times = (text, count) => text.repeat(count)
  const templates = {
    include: "{% include 'include.twig' %}",
    only: "{% include 'only.twig' only %}",
    macro: '{% macro m(a) %}{{ _self.m(a)|upper|trim }}{% endmacro %}{{ _self.m(1) }}',
    block: "{% block b %}{{ block('b') }}{% endblock %}",
    mixed:
      "{% block b %}{% for p in [1] %}{% if p %}{% include 'mixed.twig' %}{% endif %}{% endfor %}{% endblock %}",
    lists: '{% set a = [] %}{% for i in 1..99999 %}{% set a = [a] %}{% endfor %}',
    maps: '{% set a = {} %}{% for i in 1..99999 %}{% set a = {b: a} %}{% endfor %}',
    json: `{% set a = [] %}{% for i in 1..200 %}{% set a = [a] %}{% endfor %}{{ a|json_encode }}`,
    same: `{% set a = [] %}{% set b = [] %}{% for i in 1..200 %}{% set a = [a] %}{% set b = [b] %}{% endfor %}{{ a == b }}`,
    arrows: "{{ (1..9)|map(a => (1..9)|map(b => (1..9)|map(c => (1..9)|map(d => d)|join)|join)|join)|join }}",
    work: '{% for a in 1..99999 %}{% for b in 1..99999 %}{% endfor %}{% endfor %}',
    brackets: `{{ ${times('(', 130)}1${times(')', 130)} }}`,
    'many-brackets': `{{ ${times('(', 9000)}1${times(')', 9000)} }}`,
    ifs: times('{% if 1 %}', 120) + 'x' + times('{% endif %}', 120),
    'many-ifs': times('{% if 1 %}', 9000) + 'x' + times('{% endif %}', 9000),
    not: `{{ ${times('not ', 120)}1 }}`,
    'many-not': `{{ ${times('not ', 9000)}1 }}`,
    adding: `{{ 1${times(' + 1', 5000)} }}`,
    joining: `{{ 'a'${times(" ~ 'a'", 5000)} }}`,
    filters: `{{ 'a'${times('|upper', 3000)} }}`,
    dots: `{{ a${times('.b', 3000)} }}`,
  }
  const files = {
    'config/config.yml': 'site_title: Deep\n',
    'themes/default/pico-theme.yml': 'api_version: 3\n',
    'themes/default/index.twig': '{{ content }}',
    'content/index.md': 'Front',
  }
  for (const [name, text] of Object.entries(templates)) {
    files[`themes/default/${name}.twig`] = text
    files[`content/${name}.md`] = `---\nTemplate: ${name}\n---\nx`
  }
  const texts = {
    quotes: n => times('>', n),
    lists: n => times('+ ', n),
    both: n => times('> - ', n / 2),
    brackets: n => times('[', n),
    images: n => times('![', n) + times('](a)', n),
    emphasis: n => times('*a **a ', n),
    closed: n => times('**', n) + 'a' + times('**', n),
    tags: n => times('<div>', n),
    'closed-tags': n => times('<div>', n) + 'a' + times('</div>', n),
    'markdown-tags': n => times('<div markdown="1">\n', n) + 'a' + times('\n</div>', n),
    spans: n => 'a ' + times('<b>', n) + 'a' + times('</b>', n),
    staircase: n => Array.from({ length: n }, (_, i) => times('  ', i) + '- a\n').join(''),
  }
  for (const [name, make] of Object.entries(texts)) {
    for (const count of [90, 240, 2000]) files[`content/text/${name}-${count}.md`] = 'a\n\n' + make(count)
  }
  for (const count of [100, 9000]) {
    files[`content/yaml/lists-${count}.md`] = `---\na: ${times('[', count)}${times(']', count)}\n---\nx`
    files[`content/yaml/maps-${count}.md`] = `---\na: ${times('{b: ', count)}1${times('}', count)}\n---\nx`
  }
  files['content/yaml/steps.md'] =
    '---\n' + Array.from({ length: 120 }, (_, i) => times(' ', i) + 'a:\n').join('') + '---\nx'
  write(site, files)
  return site
}

function files(folder) {
  return readdirSync(folder, { recursive: true, withFileTypes: true })
    .filter(entry => entry.isFile())
    .map(entry => join(entry.parentPath, entry.name).slice(folder.length + 1))
    .sort()
}

function check(name, site, more, isFine) {
  const out = join(work, 'out', name)
  for (const part of ['native', 'wasm', 'wasm-report']) mkdirSync(join(out, part), { recursive: true })
  const start = performance.now()
  const own = spawnSync(
    native,
    ['build', '--root', site, '--out', join(out, 'native'), '--report', join(out, 'report.json'), ...more],
    { encoding: 'utf8' },
  )
  const between = performance.now()
  const other = spawnSync(
    process.execPath,
    ['--no-warnings', join(here, 'run-engine.mjs'), wasm, site, join(out, 'wasm'), join(out, 'wasm-report'), ...more],
    { encoding: 'utf8' },
  )
  const end = performance.now()
  const wrong = []
  if (own.status !== other.status || own.status !== 0) {
    wrong.push(`ended with ${own.status} and ${other.status}\n${own.stderr.slice(-500)}\n${other.stderr.slice(-1500)}`)
  } else {
    const [a, b] = [files(join(out, 'native')), files(join(out, 'wasm'))]
    if (a.join('\n') !== b.join('\n')) wrong.push(`the lists of files differ: ${a.length} and ${b.length}`)
    for (const file of a.filter(file => b.includes(file))) {
      if (!readFileSync(join(out, 'native', file)).equals(readFileSync(join(out, 'wasm', file)))) {
        wrong.push(`${file} differs`)
      }
    }
    const reports = ['report.json', 'wasm-report/report.json'].map(file => readFileSync(join(out, file), 'utf8'))
    if (reports[0] !== reports[1]) wrong.push('the reports differ')
    wrong.push(...(isFine?.(JSON.parse(reports[1])) ?? []))
    console.log(
      `${name}: ${a.length} files, ${Math.round(between - start)} ms native, ${Math.round(end - between)} ms with Node`,
    )
  }
  for (const line of wrong) console.log(`WRONG ${name}: ${line}`)
  failed ||= wrong.length > 0
}

try {
  execFileSync(native, ['--version'])
  const site = demo()
  check('demo', site, [], report => (report.pages.length > 30 ? [] : ['too few pages']))
  check('demo-address', site, ['--address', 'https://new.example/a'], report =>
    report.made.join() === 'robots.txt,sitemap.xml,feed/index.html' ? [] : ['the sitemap or feed is missing'],
  )
  check('plugins', plugins(), [], report => {
    const urls = report.pages.map(page => page.url).join(' ')
    const isFine = /page\/3/.test(urls) && /blog\/post5/.test(urls) && /open to everybody/.test(report.notes[0].text)
    if (!['old/index.html', 'assets/photo-40.png', 'plugins/TableOfContents/style.css', 'alola-search.js', 'search/alola-search.json'].every(file => report.made.includes(file))) return [`only ${report.made} is made`]
    return isFine ? [] : [`a plugin's work is missing: ${urls} ${report.notes[0].text}`]
  })
  check('deep', deep(), [], report => (report.skipped.length > 20 ? [] : ['nothing was too deep']))
  sites.forEach((site, at) => check(`site ${at + 1}`, site, []))
} finally {
  if (process.env.KEEP) console.log(work)
  else rmSync(work, { recursive: true, force: true })
}
process.exitCode = failed ? 1 : 0
