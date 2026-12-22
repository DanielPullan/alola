import assert from 'node:assert/strict';
import { test } from 'node:test';
import { isHarmless } from './harmless.mjs';

const { style } = (0, eval)(isHarmless);

test('the check on styles refuses each address of another place', () => {
  for (const css of [
    'image-set("http://a.example/x" 1x)',
    "image-set( 'http://a.example/x' 1x)",
    'image-set(/**/"http://a.example/x" 1x)',
    'image-set(/* " */ "http://a.example/x" 1x)',
    'image-set(url("data:,") 1x, "http://a.example/x" 2x)',
    'image-set(url("data:,") type("image/png"), "http://a.example/x" 2x)',
    '-webkit-image-set(url("data:,") 1x, "http://a.example/x" 2x)',
    'IMAGE-SET(var(--x, "http://a.example/x") 1x)',
    'image\\-set("http://a.example/x" 1x)',
    'image-set(url("data:,") 1x, "http://a.example/x',
    'url("http://a.example/x")',
    'url(http://a.example/x)',
    'url(/**/"http://a.example/x")',
    '\\/*;background:url(http://a.example/x)/**/',
    '@im/**/port "x"; @import "http://a.example/x"',
  ]) assert.equal(style(`p{background:${css}}`), false, css);
});

test('and lets through what the page makes', () => {
  for (const css of [
    'image-set(url("data:,") 1x, url("data:,") type("image/png") 2x)',
    'image-set(url("data:,") type("image/)png") 2x);content:"x"',
    'url("data:,")',
    'none;content:"/* image-set( */"',
    'none/* url(http://a.example/x) */',
    '\\"/*";background:url(http://a.example/x)/*"*/',
    '"\\\\"/* url(http://a.example/x) */',
  ]) assert.equal(style(`p{background:${css}}`), true, css);
});
